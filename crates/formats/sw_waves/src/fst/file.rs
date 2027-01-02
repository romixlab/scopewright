//! The bytes of a file, asked for by their place.

use super::head::FstError;
use super::unpack::{Gzip, Packed, zlib};
use ww_si::Bytes;

/// Most bytes of a file that is packed as a whole, unpacked.
const WHOLE_MAX: Bytes<u64> = Bytes::new(256 << 20);
/// Bytes of such a file that are unpacked at once.
const PIECE: Bytes<u64> = Bytes::new(256 << 10);

/// A file whose bytes can be asked for in any order.
pub trait File: Send {
    /// Why it has no bytes.
    type Error: Send;

    /// The `length` bytes from `at` on, which lie within the file.
    fn bytes(&mut self, at: Bytes<u64>, length: Bytes<u64>) -> impl Future<Output = Result<Vec<u8>, Self::Error>> + Send;
}

/// Why a file does not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure<E> {
    /// Its bytes did not come.
    File(E),
    /// Its bytes say nothing that can be read.
    Format(FstError),
}

impl<E> From<FstError> for Failure<E> {
    fn from(error: FstError) -> Self {
        Self::Format(error)
    }
}

/// Where the bytes of the blocks are: in the file, or in memory where it was packed as a whole.
#[derive(Debug)]
pub(super) struct Store {
    size: Bytes<u64>,
    unpacked: Option<Vec<u8>>,
}

/// A stretch of bytes that stands for more of them, and what it is called where that is too much.
#[derive(Debug, Clone, Copy)]
pub(super) struct Stretch {
    pub(super) at: u64,
    pub(super) length: u64,
    /// The bytes it stands for; as many as it has where it is not packed.
    pub(super) unpacked: u64,
    pub(super) what: &'static str,
    /// Most of them.
    pub(super) bytes_max: Bytes<u64>,
}

impl Store {
    /// A file of `size` bytes.
    pub(super) fn new(size: Bytes<u64>) -> Self {
        Self { size, unpacked: None }
    }

    pub(super) fn size(&self) -> Bytes<u64> {
        self.size
    }

    /// Whether the file was packed as a whole.
    pub(super) fn is_unpacked(&self) -> bool {
        self.unpacked.is_some()
    }

    /// The `length` bytes from `at` on. A length that the file names is compared with a limit before.
    pub(super) async fn bytes<F: File>(&self, file: &mut F, at: u64, length: u64) -> Result<Vec<u8>, Failure<F::Error>> {
        let end = at.checked_add(length).filter(|end| *end <= self.size.get());
        let end = end.ok_or(FstError::Damaged("lengths"))?;
        match &self.unpacked {
            Some(bytes) => {
                let range = usize::try_from(at).ok().zip(usize::try_from(end).ok());
                let bytes = range.and_then(|(at, end)| bytes.get(at..end));
                Ok(bytes.ok_or(FstError::Damaged("lengths"))?.to_vec())
            }
            None => file.bytes(Bytes::new(at), Bytes::new(length)).await.map_err(Failure::File),
        }
    }

    /// The bytes that `stretch` stands for, which zlib packed unless they would be no fewer.
    pub(super) async fn unpack<F: File>(&self, file: &mut F, stretch: Stretch) -> Result<Vec<u8>, Failure<F::Error>> {
        let Stretch { at, length, unpacked, what, bytes_max } = stretch;
        if unpacked > bytes_max.get() || length > bytes_max.get() {
            return Err(FstError::TooMany(what, bytes_max.get()).into());
        }
        let bytes = self.bytes(file, at, length).await?;
        if length == unpacked {
            return Ok(bytes);
        }
        let unpacked = usize::try_from(unpacked).ok().and_then(|unpacked| zlib(&bytes, unpacked));
        Ok(unpacked.ok_or(FstError::Damaged(what))?)
    }

    /// Unpacks the whole file, whose gzip stream lies from `at` to `end`.
    pub(super) async fn unpack_whole<F: File>(&mut self, file: &mut F, (at, end): (u64, u64)) -> Result<(), Failure<F::Error>> {
        let most = usize::try_from(WHOLE_MAX.get()).unwrap_or(usize::MAX);
        let mut gzip = Gzip::new(most);
        let refused = |packed| match packed {
            Packed::Damaged => FstError::Damaged("packed bytes"),
            Packed::TooLarge => FstError::TooMany("bytes that are packed as a whole", WHOLE_MAX.get()),
        };
        let mut from = at;
        while from < end {
            let length = PIECE.get().min(end - from);
            let piece = self.bytes(file, from, length).await?;
            gzip.feed(&piece).map_err(refused)?;
            from += length;
        }
        let unpacked = gzip.finish().map_err(refused)?;
        self.size = Bytes::new(unpacked.len() as u64);
        self.unpacked = Some(unpacked);
        Ok(())
    }
}
