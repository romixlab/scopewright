//! A file in memory whose bytes arrive in pieces, as those of a file in a browser do (FILE-22): a read of bytes that are
//! not here fails with [`WouldBlock`](io::ErrorKind::WouldBlock).

use exact_units::units::Item;
use exact_units::{Bytes, Count};
use std::collections::VecDeque;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use symphonia_core::io::MediaSource;

/// The block a reader in a browser is given bytes in.
pub const BLOCK_LEN: Bytes<u64> = Bytes::new(256 << 10);
/// Most blocks kept: the last ones asked for.
const BLOCKS_MAX: usize = 4;
/// Most times one step may ask: past it, it goes round in circles.
const ASKS_MAX: Count<Item, u32> = Count::new(1 << 22);

/// A file whose bytes arrive in pieces.
#[derive(Debug)]
pub struct Asking {
    bytes: Arc<[u8]>,
    at: u64,
    state: Arc<Mutex<State>>,
}

/// Gives an [Asking] file the bytes it lacks.
#[derive(Debug, Clone)]
pub struct Giver {
    state: Arc<Mutex<State>>,
}

/// What a file has.
#[derive(Debug)]
struct State {
    has: Has,
    len: u64,
    /// Where the last read that was refused began.
    refused: Option<u64>,
}

/// Which bytes are here.
#[derive(Debug)]
enum Has {
    /// None: a read is refused, and given when it comes again at the same place.
    None,
    /// Blocks of `len` bytes by their number, the last one given at the end.
    Blocks { len: u64, kept: VecDeque<u64> },
}

impl Asking {
    /// The file `bytes`, which refuses every read once and gives it when it is asked again.
    pub fn twice(bytes: &[u8]) -> (Self, Giver) {
        Self::new(bytes, Has::None)
    }

    /// The file `bytes`, which keeps the last four blocks of `block` bytes it was given.
    ///
    /// # Panics
    ///
    /// `block` is 0.
    pub fn in_blocks(bytes: &[u8], block: Bytes<u64>) -> (Self, Giver) {
        assert!(block.get() > 0, "a block holds bytes");
        Self::new(bytes, Has::Blocks { len: block.get(), kept: VecDeque::new() })
    }

    fn new(bytes: &[u8], has: Has) -> (Self, Giver) {
        let state = Arc::new(Mutex::new(State { has, len: bytes.len() as u64, refused: None }));
        let giver = Giver { state: Arc::clone(&state) };
        (Self { bytes: bytes.into(), at: 0, state }, giver)
    }
}

/// The state behind `state`: a test that panicked with it left it whole.
fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl State {
    /// How many bytes from `at` on are here, one after the other.
    fn there(&mut self, at: u64) -> u64 {
        match &self.has {
            Has::None if self.refused == Some(at) => u64::MAX,
            Has::None => 0,
            Has::Blocks { len, kept } => {
                let last = (at / len..).take_while(|block| kept.contains(block)).last();
                last.map_or(0, |last| (last + 1) * len - at)
            }
        }
    }

    /// Gives the bytes from `at` to `end`: of more than fit, the first.
    fn give(&mut self, at: u64, end: u64) {
        let Has::Blocks { len, kept } = &mut self.has else { return };
        for block in (at / *len..end.div_ceil(*len)).take(BLOCKS_MAX) {
            kept.retain(|other| *other != block);
            kept.push_back(block);
            if kept.len() > BLOCKS_MAX {
                kept.pop_front();
            }
        }
    }
}

impl Giver {
    /// Calls `step` until it does not lack bytes, and gives it those that `wanted` finds in its error.
    ///
    /// # Errors
    ///
    /// The first error of `step` that wants no bytes.
    ///
    /// # Panics
    ///
    /// An error names other bytes than those the file refused last, or the step asks without end.
    pub fn serve<T, E>(
        &self,
        wanted: impl Fn(&E) -> Option<(Bytes<u64>, Bytes<u32>)>,
        mut step: impl FnMut() -> Result<T, E>,
    ) -> Result<T, E> {
        let mut asks = Count::<Item, u32>::new(0);
        loop {
            let error = match step() {
                Ok(done) => return Ok(done),
                Err(error) => error,
            };
            let Some((at, len)) = wanted(&error) else { return Err(error) };
            let mut state = lock(&self.state);
            assert_eq!(state.refused, Some(at.get()), "the bytes wanted are those that were lacking");
            assert!(len.get() > 0, "no bytes are wanted at {}", at.get());
            let end = at.get().saturating_add(u64::from(len.get())).min(state.len);
            state.give(at.get(), end);
            asks += Count::new(1);
            assert!(asks < ASKS_MAX, "the step asks for bytes without end");
        }
    }
}

impl Read for Asking {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let rest = usize::try_from(self.at).ok().and_then(|at| self.bytes.get(at..)).unwrap_or_default();
        let len = rest.len().min(out.len());
        if len == 0 {
            return Ok(0);
        }
        let mut state = lock(&self.state);
        let len = len.min(usize::try_from(state.there(self.at)).unwrap_or(usize::MAX));
        if len == 0 {
            state.refused = Some(self.at);
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "the bytes are not here yet"));
        }
        state.refused = None;
        for (to, from) in out.iter_mut().zip(rest.iter().take(len)) {
            *to = *from;
        }
        self.at += len as u64;
        Ok(len)
    }
}

impl Seek for Asking {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let to = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => (self.bytes.len() as u64).checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = to.ok_or_else(|| io::Error::other("before the start"))?;
        Ok(self.at)
    }
}

impl MediaSource for Asking {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.bytes.len() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::Asking;
    use exact_units::Bytes;
    use std::io::{ErrorKind, Read as _, Seek as _, SeekFrom};

    #[test]
    fn a_read_is_refused_once() {
        let (mut file, _giver) = Asking::twice(b"abc");
        let mut out = [0; 2];
        assert_eq!(file.read(&mut out).map_err(|e| e.kind()), Err(ErrorKind::WouldBlock));
        assert_eq!(file.read(&mut out).expect("the second time"), 2);
        assert_eq!(&out, b"ab");
        assert_eq!(file.read(&mut out).map_err(|e| e.kind()), Err(ErrorKind::WouldBlock), "the next bytes");
    }

    #[test]
    fn the_last_four_blocks_are_kept() {
        let (mut file, giver) = Asking::in_blocks(&[7; 20], Bytes::new(2));
        let mut read = |at: u64| {
            let wanted = |_: &std::io::Error| Some((Bytes::new(at), Bytes::new(1)));
            let mut asked = 0;
            giver
                .serve(wanted, || {
                    asked += 1;
                    file.seek(SeekFrom::Start(at))?;
                    file.read(&mut [0; 9])
                })
                .map(|read| (read, asked))
                .expect("reads")
        };
        assert_eq!(read(1), (1, 2), "to the end of its block");
        assert_eq!([read(4), read(6), read(8), read(0)], [(2, 2), (2, 2), (2, 2), (2, 1)]);
        assert_eq!(read(4), (6, 1), "three blocks that follow each other");
        assert_eq!([read(10), read(1)], [(2, 2), (1, 2)], "the first block had to go");
    }
}
