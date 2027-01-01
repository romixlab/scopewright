//! Reads the exported file piece by piece, before its samples are wanted and after.

use eventfull_reader_module::{Desk, Recording, Result as ReadResult};
use sw_pcap::share_read;
use ww_si::Bytes;

/// Bytes of the file that are read at once.
pub(super) const PIECE: Bytes<u64> = Bytes::new(256 << 10);

/// Where the bytes of the file come from.
pub(super) enum Input<'a, 'r> {
    /// The file before its samples are wanted.
    Found(&'a mut Desk),
    /// The file while they are written.
    Written(&'a mut Recording<'r>),
}

impl Input<'_, '_> {
    /// The `len` bytes at `at`.
    pub(super) async fn bytes(&mut self, at: u64, len: u64) -> ReadResult<Vec<u8>> {
        match self {
            Self::Found(desk) => desk.bytes(at, len).await,
            Self::Written(out) => out.bytes(at, len).await,
        }
    }

    /// Rests, with `read` of `size` bytes done where that is known.
    async fn rest(&mut self, read: u64, size: u64) {
        match self {
            Self::Found(desk) => desk.rest(None).await,
            Self::Written(out) => out.rest(Some(share_read((Bytes::new(read), Bytes::new(size))))).await,
        }
    }
}

/// A stretch of the file that is read from its start to its end.
#[derive(Debug, Clone, Copy)]
pub(super) struct Stretch {
    at: u64,
    end: u64,
    /// The bytes of the file.
    size: u64,
}

impl Stretch {
    /// The `len` bytes at `at` of a file of `size` bytes.
    pub(super) fn new(at: Bytes<u64>, len: Bytes<u64>, size: Bytes<u64>) -> Self {
        Self {
            at: at.get(),
            end: at.get().saturating_add(len.get()).min(size.get()),
            size: size.get(),
        }
    }

    /// The next piece, and whether it is the last one; `None` behind it.
    pub(super) async fn next(&mut self, input: &mut Input<'_, '_>) -> ReadResult<Option<(Vec<u8>, bool)>> {
        let len = self.end.saturating_sub(self.at).min(PIECE.get());
        if len == 0 {
            return Ok(None);
        }
        input.rest(self.at, self.size).await;
        let bytes = input.bytes(self.at, len).await?;
        self.at += len;
        Ok(Some((bytes, self.at >= self.end)))
    }
}
