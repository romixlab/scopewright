//! A block of the ring as the kernel fills it (`TPACKET_V3`): packets one behind the other, each with a head.
//!
//! This is safe code over bytes that were copied out of the shared memory. No length and no offset in them is trusted: each
//! is read once and checked against the block and the packet's own place before it is used.

use crate::VlanTag;
use core::fmt;
use core::time::Duration;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// Bytes a block begins with, before its first packet (`struct tpacket_block_desc`).
pub(crate) const BLOCK_HEAD: usize = 48;
/// Bytes a packet begins with: what the kernel tells of it (`struct tpacket3_hdr`), then its address (`struct sockaddr_ll`).
pub(crate) const FRAME_HEAD: usize = ADDRESS + 20;
/// Where the address begins.
pub(crate) const ADDRESS: usize = 48;

/// Where a block tells its number of packets, and the place of the first.
pub(crate) const NUMBER_AT: usize = 12;
const FIRST_AT: usize = 16;

/// The mark of a time that the card gave (`TP_STATUS_TS_RAW_HARDWARE`).
const OF_CARD: u32 = 1 << 31;

/// A packet in a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame<'b> {
    /// When it came, since 1970.
    pub at: Nanos<u64>,
    /// Whether the card gave the time, not the kernel.
    pub is_card_time: bool,
    /// Its length on the wire, without the tag that the card took off.
    pub length: Bytes<u32>,
    /// The bytes that were kept of it.
    pub data: &'b [u8],
    /// The VLAN tag the card took off.
    pub tag: Option<VlanTag>,
    /// The kernel's number of the card it came from.
    pub card: i32,
    /// The kind of what it carries, in the byte order of the wire.
    pub protocol: [u8; 2],
}

/// What is wrong with a block. The kernel writes none like this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Broken {
    /// The block is shorter than its head, or longer than its place.
    Block,
    /// A packet begins or ends outside the block, or the next one begins inside it.
    Frame,
    /// The bytes of a packet lie outside its place.
    Data,
    /// A packet's time is none.
    Time,
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Block => "the kernel's ring gave a block of a wrong length",
            Self::Frame => "the kernel's ring gave a packet outside its block",
            Self::Data => "the kernel's ring gave a packet with bytes outside its place",
            Self::Time => "the kernel's ring gave a packet without a time",
        })
    }
}

impl core::error::Error for Broken {}

/// The packets of a block, in the order they came. It ends behind the first that is broken.
#[derive(Debug, Clone)]
pub struct Frames<'b> {
    /// The block from the next packet on.
    rest: &'b [u8],
    left: Count<Item, u32>,
}

impl<'b> Frames<'b> {
    /// The packets of `block`, which holds the bytes in use and no more.
    ///
    /// # Errors
    ///
    /// The block is shorter than its head, or its first packet begins outside it.
    pub fn new(block: &'b [u8]) -> Result<Self, Broken> {
        let head: &[u8; BLOCK_HEAD] = block.first_chunk().ok_or(Broken::Block)?;
        let left = Count::new(u32_at(head, NUMBER_AT).ok_or(Broken::Block)?);
        let first = place(u32_at(head, FIRST_AT).ok_or(Broken::Block)?);
        if left.get() == 0 {
            return Ok(Self { rest: &[], left });
        }
        let rest = block.get(first..).filter(|_| first >= BLOCK_HEAD).ok_or(Broken::Frame)?;
        Ok(Self { rest, left })
    }

    /// The next packet, whose head begins `self.rest`, and moves on behind its place.
    fn step(&mut self) -> Result<Frame<'b>, Broken> {
        let head: &[u8; FRAME_HEAD] = self.rest.first_chunk().ok_or(Broken::Frame)?;
        let next = place(u32_at(head, 0).ok_or(Broken::Frame)?);
        self.left = Count::new(self.left.get().saturating_sub(1));
        // the last one has no next, and its place ends with the block
        let (own, rest) = match (next, self.left.get()) {
            (0, 0) => (self.rest, &[][..]),
            (0, _) => return Err(Broken::Frame),
            _ => self.rest.split_at_checked(next).ok_or(Broken::Frame)?,
        };
        if own.len() < FRAME_HEAD {
            return Err(Broken::Frame);
        }
        self.rest = rest;
        frame(head, own)
    }
}

impl<'b> Iterator for Frames<'b> {
    type Item = Result<Frame<'b>, Broken>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.left.get() == 0 {
            return None;
        }
        let step = self.step();
        if step.is_err() {
            self.left = Count::new(0);
        }
        Some(step)
    }
}

/// The packet whose place is `own`, which begins with `head`.
fn frame<'b>(head: &[u8; FRAME_HEAD], own: &'b [u8]) -> Result<Frame<'b>, Broken> {
    let word = |at| u32_at(head, at).ok_or(Broken::Frame);
    let half = |at| bytes_at(head, at).map(u16::from_ne_bytes).ok_or(Broken::Frame);
    let marks = word(20)?;
    // the number of the tag has more room here than it needs
    let tag = u16::try_from(word(32)? & u32::from(u16::MAX)).unwrap_or_default();
    Ok(Frame {
        at: time(head)?,
        is_card_time: marks & OF_CARD != 0,
        length: Bytes::new(word(16)?),
        data: data(head, own)?,
        tag: VlanTag::of(marks, tag, half(36)?),
        card: bytes_at(head, ADDRESS + 4).map(i32::from_ne_bytes).ok_or(Broken::Frame)?,
        protocol: bytes_at(head, ADDRESS + 2).ok_or(Broken::Frame)?,
    })
}

/// The bytes kept of the packet whose place is `own`: they begin behind its head and end inside its place.
fn data<'b>(head: &[u8; FRAME_HEAD], own: &'b [u8]) -> Result<&'b [u8], Broken> {
    let begin = bytes_at(head, 24).map(u16::from_ne_bytes).map(usize::from).ok_or(Broken::Frame)?;
    let kept = place(u32_at(head, 12).ok_or(Broken::Frame)?);
    let data = begin.checked_add(kept).and_then(|end| own.get(begin..end));
    data.filter(|_| begin >= FRAME_HEAD).ok_or(Broken::Data)
}

/// The time a packet came. Broken is 0, and a part of a second that is a whole one or more.
fn time(head: &[u8; FRAME_HEAD]) -> Result<Nanos<u64>, Broken> {
    let whole = Duration::from_secs(u32_at(head, 4).ok_or(Broken::Frame)?.into());
    let part = Duration::from_nanos(u32_at(head, 8).ok_or(Broken::Frame)?.into());
    let at = whole.checked_add(part).filter(|_| part < Duration::from_secs(1));
    let at = at.and_then(|at| u64::try_from(at.as_nanos()).ok()).filter(|at| *at > 0);
    at.map(Nanos::new).ok_or(Broken::Time)
}

/// The number at `at` of `bytes`, in the byte order of this PC.
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes_at(bytes, at).map(u32::from_ne_bytes)
}

fn bytes_at<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk().copied()
}

/// An offset or a length of the kernel's. One too great for this PC is outside every block.
fn place(told: u32) -> usize {
    usize::try_from(told).unwrap_or(usize::MAX)
}
