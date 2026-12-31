//! A ring of blocks that the kernel fills with packets and this program empties (`TPACKET_V3`).
//!
//! A block belongs to one side at a time, as its status says. A full one is copied out and given back at once; what the
//! copy says is checked after that, by [`Frames`]. So nothing the kernel writes later can change what was checked.

use crate::block::{BLOCK_HEAD, Broken, Frames, NUMBER_AT};
use crate::memory::Shared;
use crate::options::{self, lost};
use std::io;
use std::os::fd::BorrowedFd;
use std::sync::atomic::{AtomicU32, Ordering};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Millis};

/// Bytes of a word of the shared memory.
const WORD: usize = size_of::<AtomicU32>();
/// The words of a block's head that say whose it is, how many packets it has, and how many of its bytes are in use.
const STATUS: usize = 8 / WORD;
const NUMBER: usize = NUMBER_AT / WORD;
const USED: usize = 20 / WORD;

/// The smallest block: with fewer packets in each, giving blocks back takes more of the time.
const BLOCK_MIN: Bytes<u32> = Bytes::new(256 << 10);
/// Room in a block beside the bytes of a packet: the heads of both, and the gaps between them.
const BESIDE: Bytes<u32> = Bytes::new(1 << 10);
/// The fewest blocks: with less, one that is being read is too great a part of the room.
const BLOCKS_MIN: u32 = 4;
/// The kernel hands a block over after this time, if it is not full before.
const HAND_OVER: Millis<u32> = Millis::new(10);

/// A ring of a packet socket.
#[derive(Debug)]
pub struct Ring {
    memory: Shared,
    /// The length of a block.
    block: usize,
    /// The place of the block that is full next.
    next: usize,
    /// For each place, the packets that were lost before the block that is put there next.
    lost: Vec<u32>,
    /// The block that was taken last.
    copy: Vec<u8>,
    /// How many blocks are still given, once the ring is stopped.
    left: Option<usize>,
}

/// A block that was taken out of the ring.
#[derive(Debug)]
pub struct Taken<'r> {
    /// Its packets.
    pub frames: Frames<'r>,
    /// The packets lost before its first one, for want of a free block.
    pub lost: Count<Item, u64>,
}

impl Ring {
    /// Gives `socket` a ring in at most `room`, whose blocks have room for packets of `snap` bytes.
    ///
    /// From then on its packets come through the ring alone. After an error they come as before.
    ///
    /// # Errors
    ///
    /// `room` is too small for a ring, or the kernel has none.
    pub fn open(socket: BorrowedFd<'_>, room: Bytes<u32>, snap: Bytes<u32>) -> io::Result<Self> {
        let too_large = || io::Error::new(io::ErrorKind::InvalidInput, "the packets are too large for a ring");
        let block = snap
            .get()
            .checked_add(BESIDE.get())
            .and_then(u32::checked_next_power_of_two)
            .ok_or_else(too_large)?;
        let block = block.max(BLOCK_MIN.get());
        let blocks = room.get() / block;
        if blocks < BLOCKS_MIN {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "the buffer is too small for a ring"));
        }
        options::set_ring(socket, block, blocks, HAND_OVER)?;
        let (block, blocks) = (block as usize, blocks as usize);
        let memory = match Shared::map(socket, block * blocks) {
            Ok(memory) => memory,
            Err(error) => {
                // without it the socket would go on to fill a ring that nobody can read
                options::no_ring(socket)?;
                return Err(error);
            }
        };
        Ok(Self {
            memory,
            block,
            next: 0,
            lost: vec![0; blocks],
            copy: vec![0; block],
            left: None,
        })
    }

    /// How much it holds.
    pub fn room(&self) -> Bytes<u64> {
        Bytes::new(self.block as u64 * self.lost.len() as u64)
    }

    /// Takes the next block and gives its place back to the kernel; `None` where none is ready. It never waits.
    ///
    /// `socket` is the one the ring was opened for: it tells the losses.
    ///
    /// # Errors
    ///
    /// The block is broken, or the kernel does not tell the losses.
    pub fn take(&mut self, socket: BorrowedFd<'_>) -> io::Result<Option<Taken<'_>>> {
        if self.left == Some(0) || self.standing(self.next) != Standing::Ready {
            return Ok(None);
        }
        let block = block_at(&self.memory, self.block, self.next);
        let used = read(block, USED) as usize;
        if !(BLOCK_HEAD..=self.block).contains(&used) {
            return Err(io::Error::other(Broken::Block));
        }
        for (to, word) in self.copy.as_chunks_mut::<WORD>().0.iter_mut().zip(block).take(used.div_ceil(WORD)) {
            *to = word.load(Ordering::Relaxed).to_ne_bytes();
        }
        give_back(block);
        // Packets are lost while no block is free. So all that were lost until now came before the block that is put here next.
        let now = lost(socket)?;
        let before = self.lost.get_mut(self.next).map_or(0, |place| std::mem::replace(place, now));
        self.next = (self.next + 1) % self.lost.len();
        self.left = self.left.map(|left| left - 1);
        let frames = Frames::new(self.copy.get(..used).unwrap_or_default()).map_err(io::Error::other)?;
        Ok(Some(Taken { frames, lost: Count::new(before.into()) }))
    }

    /// Ends the ring: [`Self::take`] gives the packets that came before this call, and no later block.
    pub fn stop(&mut self) {
        let from_next = (0..self.lost.len()).map(|ahead| self.standing((self.next + ahead) % self.lost.len()));
        // behind the blocks that are ready stands the one the kernel fills
        let mut left = 0;
        for standing in from_next {
            left += usize::from(standing != Standing::Empty);
            if standing != Standing::Ready {
                break;
            }
        }
        self.left = Some(left);
    }

    /// Whether the next block has packets that are still to be taken. The kernel hands it over soon, and the socket can then
    /// be read.
    pub fn has_more(&self) -> bool {
        self.left != Some(0) && self.standing(self.next) != Standing::Empty
    }

    /// The packets that were lost after the last one that was taken, until the last call of [`Self::take`].
    pub fn lost_after(&self) -> Count<Item, u64> {
        Count::new(self.lost.iter().map(|lost| u64::from(*lost)).sum())
    }

    /// How the block at `place` stands.
    fn standing(&self, place: usize) -> Standing {
        let block = block_at(&self.memory, self.block, place);
        // what the kernel wrote before it handed the block over is seen after this
        let status = block.get(STATUS).map_or(0, |status| status.load(Ordering::Acquire));
        if status & libc::TP_STATUS_USER != 0 {
            Standing::Ready
        } else if read(block, NUMBER) > 0 {
            Standing::Filling
        } else {
            Standing::Empty
        }
    }
}

/// How a block stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// It is this program's to read.
    Ready,
    /// The kernel puts packets into it.
    Filling,
    /// It is the kernel's and has no packets.
    Empty,
}

/// The words of the block at `place` of `memory`, where each has `len` bytes.
fn block_at(memory: &Shared, len: usize, place: usize) -> &[AtomicU32] {
    memory.words().chunks_exact(len / WORD).nth(place).unwrap_or_default()
}

/// The word `at` of `block`.
fn read(block: &[AtomicU32], at: usize) -> u32 {
    block.get(at).map_or(0, |word| word.load(Ordering::Relaxed))
}

/// Gives `block` back to the kernel, without packets: it sets their number only once it begins to fill the block.
fn give_back(block: &[AtomicU32]) {
    if let (Some(packets), Some(status)) = (block.get(NUMBER), block.get(STATUS)) {
        packets.store(0, Ordering::Relaxed);
        // what was read and written before this is done before the kernel sees it
        status.store(libc::TP_STATUS_KERNEL, Ordering::Release);
    }
}

/// The places in [`block`](crate::block) are those of the kernel's structures.
const _: () = {
    use crate::block::{ADDRESS, FRAME_HEAD};
    use std::mem::offset_of;
    const HEAD: usize = offset_of!(libc::tpacket_block_desc, hdr);
    assert!(size_of::<libc::tpacket_block_desc>() == BLOCK_HEAD, "the head of a block");
    assert!(HEAD + offset_of!(libc::tpacket_hdr_v1, block_status) == STATUS * WORD, "its status");
    assert!(HEAD + offset_of!(libc::tpacket_hdr_v1, num_pkts) == NUMBER_AT, "its number of packets");
    assert!(HEAD + offset_of!(libc::tpacket_hdr_v1, offset_to_first_pkt) == 16, "its first packet");
    assert!(HEAD + offset_of!(libc::tpacket_hdr_v1, blk_len) == USED * WORD, "its length in use");
    assert!(libc::TPACKET3_HDRLEN == FRAME_HEAD, "the head of a packet");
    assert!(size_of::<libc::tpacket3_hdr>() == ADDRESS, "the address behind it");
    assert!(offset_of!(libc::tpacket3_hdr, tp_sec) == 4, "a packet's seconds");
    assert!(offset_of!(libc::tpacket3_hdr, tp_nsec) == 8, "its nanoseconds");
    assert!(offset_of!(libc::tpacket3_hdr, tp_snaplen) == 12, "the bytes kept");
    assert!(offset_of!(libc::tpacket3_hdr, tp_len) == 16, "its length");
    assert!(offset_of!(libc::tpacket3_hdr, tp_status) == 20, "its marks");
    assert!(offset_of!(libc::tpacket3_hdr, tp_mac) == 24, "where its bytes begin");
    assert!(
        offset_of!(libc::tpacket3_hdr, hv1) + offset_of!(libc::tpacket_hdr_variant1, tp_vlan_tci) == 32,
        "its tag"
    );
    assert!(
        offset_of!(libc::tpacket3_hdr, hv1) + offset_of!(libc::tpacket_hdr_variant1, tp_vlan_tpid) == 36,
        "the tag's kind"
    );
    assert!(offset_of!(libc::sockaddr_ll, sll_protocol) == 2, "what it carries");
    assert!(offset_of!(libc::sockaddr_ll, sll_ifindex) == 4, "its card");
};
