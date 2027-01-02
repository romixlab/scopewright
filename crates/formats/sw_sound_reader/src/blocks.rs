//! The bytes of a file that are at hand, read as a file: a read of others says which it lacks.

use core::ops::Range;
use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use symphonia_core::io::MediaSource;
use ww_si::Bytes;

/// The bytes asked for at once. They begin at a multiple of it.
const BLOCK_LEN: Bytes<u64> = Bytes::new(256 << 10);
/// Most bytes of the file a job keeps: four blocks, which `sw_sound_files` needs to go on.
const KEPT_MAX: Bytes<u64> = Bytes::new(1 << 20);
/// Most blocks kept.
const BLOCKS_MAX: usize = (KEPT_MAX.get() / BLOCK_LEN.get()) as usize;

/// The blocks of a file asked for last. Its clones are the same.
#[derive(Clone)]
pub(crate) struct Blocks(Arc<Mutex<State>>);

struct State {
    size: Bytes<u64>,
    /// The one asked for last at the end.
    kept: VecDeque<Block>,
}

/// A stretch of the file.
struct Block {
    at: u64,
    bytes: Vec<u8>,
}

impl Blocks {
    /// No byte yet of a file of `size`.
    pub(crate) fn new(size: Bytes<u64>) -> Self {
        Self(Arc::new(Mutex::new(State { size, kept: VecDeque::new() })))
    }

    /// The first bytes, `head`, of a file of `size`.
    pub(crate) fn of_head(head: &[u8], size: Bytes<u64>) -> Self {
        let blocks = Self::new(size);
        blocks.put(0, head.to_vec());
        blocks
    }

    /// How long the file is.
    pub(crate) fn size(&self) -> Bytes<u64> {
        self.lock().size
    }

    /// The file, which gives the bytes that are here.
    pub(crate) fn source(&self) -> Box<dyn MediaSource> {
        Box::new(Source { blocks: self.clone(), at: 0 })
    }

    /// The blocks to [put](Self::put) for the `len` bytes at `at`: those that are not here. The others stay.
    pub(crate) fn lacking(&self, at: Bytes<u64>, len: Bytes<u32>) -> Vec<Range<u64>> {
        let mut state = self.lock();
        let size = state.size.get();
        let end = at.get().saturating_add(u64::from(len.get())).min(size);
        let first = at.get() / BLOCK_LEN.get();
        let mut lacking = Vec::new();
        for start in (first..).take(BLOCKS_MAX).map(|block| block * BLOCK_LEN.get()).take_while(|start| *start < end) {
            match state.kept.iter().position(|kept| kept.at == start).and_then(|place| state.kept.remove(place)) {
                Some(block) => state.kept.push_back(block),
                None => lacking.push(start..size.min(start + BLOCK_LEN.get())),
            }
        }
        lacking
    }

    /// Keeps the block `bytes` at `at`, and forgets the one asked for longest ago where there are too many.
    pub(crate) fn put(&self, at: u64, bytes: Vec<u8>) {
        let mut state = self.lock();
        if state.kept.len() >= BLOCKS_MAX {
            state.kept.pop_front();
        }
        state.kept.push_back(Block { at, bytes });
    }

    /// The state. No panic leaves it half changed.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The file as its reader sees it.
struct Source {
    blocks: Blocks,
    at: u64,
}

impl Read for Source {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let state = self.blocks.lock();
        if self.at >= state.size.get() || out.is_empty() {
            return Ok(0);
        }
        let there = |block: &Block| {
            let from = usize::try_from(self.at.checked_sub(block.at)?).ok()?;
            let there = block.bytes.get(from..).filter(|there| !there.is_empty())?;
            let len = there.len().min(out.len());
            Some((from, len))
        };
        let found = state.kept.iter().find_map(|block| there(block).map(|(from, len)| (block, from, len)));
        let Some((block, from, len)) = found else {
            return Err(ErrorKind::WouldBlock.into());
        };
        // both stretches have `len` bytes, by its making
        if let (Some(to), Some(bytes)) = (out.get_mut(..len), block.bytes.get(from..from + len)) {
            to.copy_from_slice(bytes);
        }
        self.at += len as u64;
        Ok(len)
    }
}

impl Seek for Source {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.blocks.size().get().checked_add_signed(by),
        };
        self.at = at.ok_or(ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

impl MediaSource for Source {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.blocks.size().get())
    }
}

#[cfg(test)]
mod tests {
    use super::{BLOCK_LEN, Blocks};
    use std::io::{ErrorKind, Read as _, Seek as _, SeekFrom};
    use ww_si::Bytes;

    const LEN: u64 = BLOCK_LEN.get();

    /// Puts block `n` of a file, all bytes `n`.
    fn put(blocks: &Blocks, n: u8) {
        blocks.put(u64::from(n) * LEN, vec![n; LEN as usize]);
    }

    #[test]
    fn a_read_gives_what_is_here_and_says_what_is_not() {
        let blocks = Blocks::new(Bytes::new(3 * LEN + 5));
        let mut source = blocks.source();
        let mut two = [9; 2];
        assert_eq!(source.read(&mut two).expect_err("nothing is here").kind(), ErrorKind::WouldBlock);
        put(&blocks, 0);
        put(&blocks, 1);
        source.seek(SeekFrom::Start(LEN - 1)).expect("seeks");
        assert_eq!(source.read(&mut two).expect("here"), 1, "up to the end of the block");
        source.read_exact(&mut two).expect("here");
        assert_eq!(two, [1, 1]);
        blocks.put(3 * LEN, vec![3; 5]);
        source.seek(SeekFrom::End(-1)).expect("seeks");
        assert_eq!(source.read(&mut two).expect("here"), 1);
        assert_eq!(source.read(&mut two).expect("the end"), 0);
        assert_eq!(source.byte_len(), Some(3 * LEN + 5));
    }

    /// The start and end of the blocks lacking for `len` bytes at `at`.
    fn lacking(blocks: &Blocks, at: u64, len: u32) -> Vec<(u64, u64)> {
        blocks
            .lacking(Bytes::new(at), Bytes::new(len))
            .into_iter()
            .map(|block| (block.start, block.end))
            .collect()
    }

    #[test]
    fn the_last_four_blocks_asked_for_are_kept() {
        let blocks = Blocks::new(Bytes::new(8 * LEN));
        (0..4).for_each(|n| put(&blocks, n));
        assert!(lacking(&blocks, 3, 5).is_empty(), "block 0 is here, and was asked for again");
        assert_eq!(lacking(&blocks, 4 * LEN - 1, 2), [(4 * LEN, 5 * LEN)], "block 3 is here");
        put(&blocks, 4);
        assert!(lacking(&blocks, 0, 1).is_empty());
        assert_eq!(lacking(&blocks, LEN, 1), [(LEN, 2 * LEN)], "the one asked for longest ago went");
    }

    #[test]
    fn the_last_block_ends_with_the_file() {
        let blocks = Blocks::new(Bytes::new(LEN + 5));
        assert_eq!(lacking(&blocks, LEN - 1, 100), [(0, LEN), (LEN, LEN + 5)]);
    }
}
