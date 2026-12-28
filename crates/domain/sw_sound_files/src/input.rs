//! The bytes of a file, asked for by where they stand, and those of a step kept until the step is done.

use core::fmt;
use exact_units::Bytes;
use std::io::{self, ErrorKind, Read as _, Seek as _, SeekFrom};
use symphonia_core::io::MediaSource;

/// Most bytes wanted at once: with any start they lie in at most three blocks of 256 KiB, so a caller that keeps four can
/// give them all.
const WANTED_MAX: Bytes<u32> = Bytes::new(512 << 10);
/// Most memory the reads of one step are kept in: over what the longest tables, the longest search and the longest tags of
/// any format here take together.
const LOG_MAX: Bytes<u64> = Bytes::new(160 << 20);
/// Memory of a log that is worth giving back once a step is done.
const LOG_KEPT_MAX: Bytes<u64> = Bytes::new(1 << 20);

/// The bytes a source has not got yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) at: Bytes<u64>,
    pub(crate) len: Bytes<u32>,
}

impl fmt::Display for Wanted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes of the file from byte {} on are not here yet", self.len.get(), self.at.get())
    }
}

impl core::error::Error for Wanted {}

impl Wanted {
    /// The bytes `error`, one of [Input], wants; none for any other error.
    pub(crate) fn of(error: &io::Error) -> Option<Self> {
        error.get_ref()?.downcast_ref().copied()
    }
}

/// The source of a file's bytes. Every read names its place, so one that failed can be asked again.
///
/// A source may answer a read with an error of kind [ErrorKind::WouldBlock] while it has not got the bytes. The read then
/// fails with [Wanted], and what it got before is kept. A step of several reads is asked again from its start:
/// [Self::restart] makes its reads give what they gave, so only the one that failed goes to the source. [Self::forget] ends
/// the step.
pub(crate) struct Input {
    source: Box<dyn MediaSource>,
    /// Where the source stands; none after a read or a seek that failed.
    at: Option<u64>,
    len: Bytes<u64>,
    begun: Begun,
    log: Log,
}

/// A read that may have stopped on its way.
#[derive(Default)]
struct Begun {
    at: u64,
    bytes: Vec<u8>,
}

/// The reads of a step, in their order.
#[derive(Default)]
struct Log {
    reads: Vec<Logged>,
    /// Their bytes, one after the other.
    bytes: Vec<u8>,
    /// The read asked next, when the step is asked again.
    next: usize,
    /// A read was not kept, for the log would take more than [LOG_MAX].
    is_full: bool,
}

/// A read of a step.
struct Logged {
    at: Bytes<u64>,
    len: Bytes<u32>,
    /// Where its bytes end in those of the log.
    end: usize,
}

impl Log {
    /// The bytes of the next read, when it is the one of `len` bytes from `at` on.
    fn next(&mut self, at: Bytes<u64>, len: Bytes<u32>) -> Option<&[u8]> {
        let from = self.next.checked_sub(1).and_then(|last| self.reads.get(last)).map_or(0, |last| last.end);
        let read = self.reads.get(self.next)?;
        if (read.at, read.len) != (at, len) {
            // the step went another way than before
            self.reads.truncate(self.next);
            self.bytes.truncate(from);
            return None;
        }
        self.next += 1;
        self.bytes.get(from..read.end)
    }

    /// Keeps `bytes`, what the read of `len` bytes from `at` on gave.
    fn put(&mut self, (at, len): (Bytes<u64>, Bytes<u32>), bytes: &[u8]) {
        let taken = self.bytes.len() + bytes.len() + (self.reads.len() + 1) * size_of::<Logged>();
        if self.is_full || taken as u64 > LOG_MAX.get() {
            self.is_full = true;
            return;
        }
        self.bytes.extend_from_slice(bytes);
        self.reads.push(Logged { at, len, end: self.bytes.len() });
        self.next = self.reads.len();
    }

    fn clear(&mut self) {
        if self.bytes.capacity() as u64 > LOG_KEPT_MAX.get() {
            *self = Self::default();
        }
        self.reads.clear();
        self.bytes.clear();
        self.next = 0;
        self.is_full = false;
    }
}

impl Input {
    /// The bytes of `source`.
    pub(crate) fn new(mut source: Box<dyn MediaSource>) -> io::Result<Self> {
        let len = match source.byte_len() {
            Some(len) => len,
            None => source.seek(SeekFrom::End(0))?,
        };
        Ok(Self {
            source,
            at: None,
            len: Bytes::new(len),
            begun: Begun::default(),
            log: Log::default(),
        })
    }

    /// How long the file is.
    pub(crate) const fn len(&self) -> Bytes<u64> {
        self.len
    }

    /// Begins the step again: its reads give what they gave, as long as they are the same.
    pub(crate) const fn restart(&mut self) {
        self.log.next = 0;
    }

    /// Ends the step: its reads are kept no longer.
    pub(crate) fn forget(&mut self) {
        self.log.clear();
    }

    /// Replaces `out` with the `len` bytes from `at` on: fewer only where the file ends. The step keeps them.
    pub(crate) fn read(&mut self, at: Bytes<u64>, len: Bytes<u32>, out: &mut Vec<u8>) -> io::Result<()> {
        if let Some(bytes) = self.log.next(at, len) {
            out.clear();
            out.extend_from_slice(bytes);
            return Ok(());
        }
        match self.read_once(at, len, out) {
            Ok(()) => {
                self.log.put((at, len), out);
                Ok(())
            }
            Err(e) if self.log.is_full && Wanted::of(&e).is_some() => {
                // asked again, the step would want bytes it had before, without end
                Err(io::Error::other("more of the file is needed at once than is kept"))
            }
            Err(e) => Err(e),
        }
    }

    /// Replaces `out` with the `len` bytes from `at` on, as [Self::read] does, for a step that reads nothing else or keeps
    /// them itself.
    pub(crate) fn read_once(&mut self, at: Bytes<u64>, len: Bytes<u32>, out: &mut Vec<u8>) -> io::Result<()> {
        out.clear();
        let whole = len.get() as usize;
        if self.begun.at != at.get() || self.begun.bytes.len() > whole {
            self.begun.bytes.clear();
        }
        self.begun.at = at.get();
        let from = at.get().saturating_add(self.begun.bytes.len() as u64);
        if self.at != Some(from) {
            self.at = None;
            self.source.seek(SeekFrom::Start(from))?;
        }
        self.at = None;
        let room = whole - self.begun.bytes.len();
        // what comes before an error stays in `begun`
        match (&mut self.source).take(room as u64).read_to_end(&mut self.begun.bytes) {
            Ok(read) => {
                self.at = from.checked_add(read as u64);
                core::mem::swap(out, &mut self.begun.bytes);
                Ok(())
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => Err(io::Error::new(ErrorKind::WouldBlock, self.lacking(len))),
            Err(e) => Err(e),
        }
    }

    /// What the read of `len` bytes that has begun still lacks.
    fn lacking(&self, len: Bytes<u32>) -> Wanted {
        let read = self.begun.bytes.len() as u64;
        let at = self.begun.at.saturating_add(read);
        let left = u64::from(len.get()).saturating_sub(read);
        let there = self.len.get().saturating_sub(at);
        let len = left.min(there).clamp(1, u64::from(WANTED_MAX.get()));
        Wanted { at: Bytes::new(at), len: Bytes::new(len as u32) }
    }

    /// The `N` bytes from `at` on; none where the file ends before.
    pub(crate) fn array<const N: usize>(&mut self, at: Bytes<u64>) -> io::Result<Option<[u8; N]>> {
        let mut bytes = Vec::with_capacity(N);
        self.read(at, Bytes::new(N as u32), &mut bytes)?;
        Ok(bytes.first_chunk().copied())
    }

    /// The source again, at its start.
    pub(crate) fn into_source(mut self) -> io::Result<Box<dyn MediaSource>> {
        self.source.seek(SeekFrom::Start(0))?;
        Ok(self.source)
    }
}

/// The `N` bytes of `bytes` from `at` on; none where they end before.
pub(crate) fn field<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk().copied()
}

/// What `known` says of the four letters `code`; none for others.
pub(crate) fn known<T: Copy>(code: [u8; 4], known: &[([u8; 4], T)]) -> Option<T> {
    known.iter().find(|(own, _)| *own == code).map(|(_, what)| *what)
}

/// The big-endian number of 16 bits at `at` of `bytes`.
pub(crate) fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    field(bytes, at).map(u16::from_be_bytes)
}

/// The big-endian number of 32 bits at `at` of `bytes`.
pub(crate) fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    field(bytes, at).map(u32::from_be_bytes)
}

/// The big-endian number of 64 bits at `at` of `bytes`.
pub(crate) fn be64(bytes: &[u8], at: usize) -> Option<u64> {
    field(bytes, at).map(u64::from_be_bytes)
}

/// The little-endian number of 16 bits at `at` of `bytes`.
pub(crate) fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    field(bytes, at).map(u16::from_le_bytes)
}

/// The little-endian number of 32 bits at `at` of `bytes`.
pub(crate) fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    field(bytes, at).map(u32::from_le_bytes)
}

/// The little-endian number of 64 bits at `at` of `bytes`.
pub(crate) fn le64(bytes: &[u8], at: usize) -> Option<u64> {
    field(bytes, at).map(u64::from_le_bytes)
}

#[cfg(test)]
#[expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]
mod tests {
    use super::{Input, WANTED_MAX, Wanted};
    use exact_units::Bytes;
    use sw_sound_testkit::asking::Asking;

    fn wanted(at: u64, len: u32) -> Option<Wanted> {
        Some(Wanted { at: Bytes::new(at), len: Bytes::new(len) })
    }

    #[test]
    fn a_step_asked_again_reads_only_what_it_lacked() {
        let (source, _giver) = Asking::twice(b"0123456789");
        let mut input = Input::new(Box::new(source)).expect("opens");
        let mut out = Vec::new();
        let lacks = |result: std::io::Result<()>| result.err().and_then(|e| Wanted::of(&e));
        assert_eq!(lacks(input.read(Bytes::new(2), Bytes::new(3), &mut out)), wanted(2, 3));
        input.restart();
        input.read(Bytes::new(2), Bytes::new(3), &mut out).expect("the second time");
        assert_eq!(out, b"234");
        assert_eq!(lacks(input.read(Bytes::new(8), Bytes::new(9), &mut out)), wanted(8, 2), "to the end of the file");
        input.restart();
        input.read(Bytes::new(2), Bytes::new(3), &mut out).expect("kept");
        assert_eq!(out, b"234");
        input.read(Bytes::new(8), Bytes::new(9), &mut out).expect("the second time");
        assert_eq!(out, b"89");
        input.forget();
        assert_eq!(lacks(input.read(Bytes::new(2), Bytes::new(3), &mut out)), wanted(2, 3), "another step");
    }

    #[test]
    fn a_long_read_goes_on_where_it_stopped() {
        let bytes: Vec<u8> = (0..3_000_000u32).map(|n| (n % 251) as u8).collect();
        let (source, giver) = Asking::in_blocks(&bytes, Bytes::new(256 << 10));
        let mut input = Input::new(Box::new(source)).expect("opens");
        let mut out = Vec::new();
        let read = giver.serve(
            |e| {
                let wanted = Wanted::of(e)?;
                assert!(wanted.len <= WANTED_MAX, "{wanted:?}");
                Some((wanted.at, wanted.len))
            },
            || input.read_once(Bytes::new(100), Bytes::new(2_900_000), &mut out),
        );
        read.expect("reads");
        assert!(out == bytes[100..2_900_100], "other bytes");
    }
}
