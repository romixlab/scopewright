//! The bytes of a file, asked for by where they stand.

use exact_units::Bytes;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use symphonia_core::io::MediaSource;

/// The source of a file's bytes. Every read names its place, so one that failed can be asked again.
pub(crate) struct Input {
    source: Box<dyn MediaSource>,
    /// Where the source stands; none after a read or a seek that failed.
    at: Option<u64>,
    len: Bytes<u64>,
}

impl Input {
    /// The bytes of `source`.
    pub(crate) fn new(mut source: Box<dyn MediaSource>) -> io::Result<Self> {
        let len = match source.byte_len() {
            Some(len) => len,
            None => source.seek(SeekFrom::End(0))?,
        };
        Ok(Self { source, at: None, len: Bytes::new(len) })
    }

    /// How long the file is.
    pub(crate) const fn len(&self) -> Bytes<u64> {
        self.len
    }

    /// Replaces `out` with the `len` bytes from `at` on: fewer only where the file ends.
    pub(crate) fn read(&mut self, at: Bytes<u64>, len: Bytes<u32>, out: &mut Vec<u8>) -> io::Result<()> {
        out.clear();
        if self.at != Some(at.get()) {
            self.at = None;
            self.source.seek(SeekFrom::Start(at.get()))?;
        }
        self.at = None;
        let read = (&mut self.source).take(u64::from(len.get())).read_to_end(out)?;
        self.at = at.get().checked_add(read as u64);
        Ok(())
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
