//! What the program writes: a pcapng capture (draft-ietf-opsawg-pcapng), in the byte order of this PC.

use crate::tap::{About, Counts};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// The types of the blocks.
const SECTION: u32 = 0x0a0d_0d0a;
const INTERFACE: u32 = 1;
const STATISTICS: u32 = 5;
const PACKET: u32 = 6;

/// A comment, in any block.
const COMMENT: u16 = 1;
/// The program that wrote the section.
const PROGRAM: u16 = 4;
/// Options of an interface: its name, and the steps of its times as a negative power of ten.
const NAME: u16 = 2;
const RESOLUTION: u16 = 9;
/// The packets lost between the one before and this one.
const LOST: u16 = 4;
/// Options of the statistics: packets read, and packets the kernel dropped.
const READ: u16 = 4;
const DROPPED: u16 = 5;

/// A packet as it is written.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Packet<'p> {
    pub(crate) at: Nanos<u64>,
    /// Its length on the wire.
    pub(crate) length: Bytes<u32>,
    /// Its bytes in three parts, one right behind the other.
    pub(crate) data: [&'p [u8]; 3],
    /// Packets lost since the one before it; `None` where the kernel does not say.
    pub(crate) lost: Option<Count<Item, u64>>,
    pub(crate) comment: Option<&'static str>,
}

/// The packets of one source, on their way into a capture.
#[derive(Debug)]
pub(crate) struct Packets<'o> {
    pub(crate) out: &'o mut Vec<u8>,
    pub(crate) interface: u32,
    pub(crate) counts: &'o mut Counts,
}

impl Packets<'_> {
    /// Adds `packet`.
    pub(crate) fn put(&mut self, packet: Packet<'_>) {
        self.counts.add(packet.lost);
        let kept = packet.data.iter().map(|part| part.len()).sum::<usize>();
        block(self.out, PACKET, |out| {
            u32s(out, [self.interface]);
            time(out, packet.at);
            u32s(out, [len_of(kept), packet.length.get()]);
            for part in packet.data {
                out.extend_from_slice(part);
            }
            pad(out, kept);
            if let Some(lost) = packet.lost.filter(|lost| lost.get() > 0) {
                option(out, LOST, &lost.get().to_ne_bytes());
            }
            if let Some(comment) = packet.comment {
                option(out, COMMENT, comment.as_bytes());
            }
        });
    }
}

/// The start of a capture with `interfaces`.
pub(crate) fn begin(out: &mut Vec<u8>, interfaces: impl IntoIterator<Item = About>) {
    block(out, SECTION, |out| {
        // the mark of the byte order, version 1.0, and a section of any length
        u32s(out, [0x1a2b_3c4d]);
        u16s(out, [1, 0]);
        out.extend_from_slice(&u64::MAX.to_ne_bytes());
        option(out, PROGRAM, b"scopewright-capture");
    });
    for about in interfaces {
        block(out, INTERFACE, |out| {
            u16s(out, [about.link.0, 0]);
            u32s(out, [about.snap.get()]);
            option(out, NAME, about.name.as_bytes());
            option(out, RESOLUTION, &[9]);
            option(out, COMMENT, about.notes.as_bytes());
        });
    }
}

/// How the source `interface` stands at `at`, its last word: why it ended, where nobody stopped it.
pub(crate) fn end(out: &mut Vec<u8>, (interface, at): (u32, Nanos<u64>), counts: Counts, why: Option<&str>) {
    block(out, STATISTICS, |out| {
        u32s(out, [interface]);
        time(out, at);
        option(out, READ, &counts.read.get().to_ne_bytes());
        if let Some(lost) = counts.lost {
            option(out, DROPPED, &lost.get().to_ne_bytes());
        }
        if let Some(why) = why {
            option(out, COMMENT, why.as_bytes());
        }
    });
}

/// Writes a block of `kind` with what `body` adds, its length before and behind it.
fn block(out: &mut Vec<u8>, kind: u32, body: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    u32s(out, [kind, 0]);
    body(out);
    let total = len_of(out.len() - start + 4);
    u32s(out, [total]);
    if let Some(place) = out.get_mut(start + 4..start + 8) {
        place.copy_from_slice(&total.to_ne_bytes());
    }
}

/// Writes an option. The last one of a block needs no end behind it.
fn option(out: &mut Vec<u8>, kind: u16, value: &[u8]) {
    let len = u16::try_from(value.len()).expect("the values are short, and written here");
    u16s(out, [kind, len]);
    out.extend_from_slice(value);
    pad(out, value.len());
}

/// Fills up to whole words behind `len` bytes.
fn pad(out: &mut Vec<u8>, len: usize) {
    out.extend(core::iter::repeat_n(0, len.next_multiple_of(4) - len));
}

/// A time, its upper half first.
fn time(out: &mut Vec<u8>, at: Nanos<u64>) {
    let at = at.get();
    u32s(out, [(at >> 32) as u32, (at & u64::from(u32::MAX)) as u32]);
}

fn u32s<const N: usize>(out: &mut Vec<u8>, values: [u32; N]) {
    out.extend(values.iter().flat_map(|value| value.to_ne_bytes()));
}

fn u16s<const N: usize>(out: &mut Vec<u8>, values: [u16; N]) {
    out.extend(values.iter().flat_map(|value| value.to_ne_bytes()));
}

/// The length of what is held in memory.
fn len_of(len: usize) -> u32 {
    u32::try_from(len).expect("a packet is cut to far less")
}
