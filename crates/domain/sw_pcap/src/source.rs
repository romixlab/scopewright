//! The bytes of a file, read forward within limits.

use crate::PcapError;
use ww_si::Bytes;

/// The byte order of a file or of a section of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    Big,
    Little,
}

impl Order {
    pub(crate) fn u16(self, bytes: [u8; 2]) -> u16 {
        match self {
            Self::Big => u16::from_be_bytes(bytes),
            Self::Little => u16::from_le_bytes(bytes),
        }
    }

    pub(crate) fn u32(self, bytes: [u8; 4]) -> u32 {
        match self {
            Self::Big => u32::from_be_bytes(bytes),
            Self::Little => u32::from_le_bytes(bytes),
        }
    }

    pub(crate) fn u64(self, bytes: [u8; 8]) -> u64 {
        match self {
            Self::Big => u64::from_be_bytes(bytes),
            Self::Little => u64::from_le_bytes(bytes),
        }
    }
}

/// Why a step gives nothing now.
#[derive(Debug)]
pub(crate) enum Stop {
    /// It needs more of the file.
    Hungry,
    /// The file is over.
    End,
    /// The file is damaged or cut.
    Failed(PcapError),
}

impl From<PcapError> for Stop {
    fn from(error: PcapError) -> Self {
        Self::Failed(error)
    }
}

/// Bytes to pass over that did not come yet.
#[derive(Debug, Clone, Copy)]
struct Skip {
    left: Bytes<u64>,
    /// Where the block they belong to begins.
    of: Bytes<u64>,
}

/// The part of a file that came and is not read yet.
#[derive(Debug, Default)]
pub(crate) struct Source {
    held: Vec<u8>,
    /// Bytes of `held` that are read.
    read: usize,
    /// Bytes of the file read so far.
    at: Bytes<u64>,
    skip: Option<Skip>,
    /// Nothing follows what is held.
    is_last: bool,
}

impl Source {
    /// Takes the next bytes of the file.
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        self.held.drain(..self.read);
        self.read = 0;
        self.held.extend_from_slice(bytes);
    }

    /// Says that nothing follows.
    pub(crate) fn end(&mut self) {
        self.is_last = true;
    }

    /// How far into the file it read.
    pub(crate) fn at(&self) -> Bytes<u64> {
        self.at
    }

    fn left(&self) -> &[u8] {
        self.held.get(self.read..).unwrap_or_default()
    }

    /// Passes over what was still to pass over, then says where the next block begins: a step reads from there on, and again
    /// after [Stop::Hungry].
    pub(crate) fn begin(&mut self) -> Result<Bytes<u64>, Stop> {
        if let Some(Skip { left, of }) = self.skip.take() {
            self.pass(left, of);
        }
        match self.skip {
            Some(skip) if self.is_last => Err(PcapError::Cut { at: skip.of }.into()),
            Some(_) => Err(Stop::Hungry),
            None if self.left().is_empty() => Err(if self.is_last { Stop::End } else { Stop::Hungry }),
            None => Ok(self.at),
        }
    }

    /// The next `count` bytes, of the block that begins at `of`. They stay to be read.
    // spirit-level: allow(exact-units-plain-number) the length of a slice, which `get` takes as a usize
    pub(crate) fn front(&self, count: usize, of: Bytes<u64>) -> Result<&[u8], Stop> {
        self.left().get(..count).ok_or(if self.is_last {
            PcapError::Cut { at: of }.into()
        } else {
            Stop::Hungry
        })
    }

    /// Passes over `count` bytes of the block that begins at `of`, also those that did not come yet.
    pub(crate) fn pass(&mut self, count: Bytes<u64>, of: Bytes<u64>) {
        let here = usize::try_from(count.get()).unwrap_or(usize::MAX).min(self.left().len());
        self.read += here;
        self.at = Bytes::new(self.at.get().saturating_add(here as u64));
        let left = Bytes::new(count.get().saturating_sub(here as u64));
        self.skip = (left.get() > 0).then_some(Skip { left, of });
    }

    /// The `count` bytes before the last `after` that were read.
    // spirit-level: allow(exact-units-plain-number) the length of a slice, which `get` takes as a usize
    pub(crate) fn behind(&self, count: usize, after: usize) -> &[u8] {
        let end = self.read.saturating_sub(after);
        self.held.get(end.saturating_sub(count)..end).unwrap_or_default()
    }
}

/// The values of a block or a header, read one after another; a read past its end gives nothing.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Values<'b> {
    pub(crate) left: &'b [u8],
    pub(crate) order: Order,
}

impl<'b> Values<'b> {
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (value, left) = self.left.split_first_chunk()?;
        self.left = left;
        Some(*value)
    }

    pub(crate) fn u16(&mut self) -> Option<u16> {
        self.array().map(|bytes| self.order.u16(bytes))
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.array().map(|bytes| self.order.u32(bytes))
    }

    pub(crate) fn u64(&mut self) -> Option<u64> {
        self.array().map(|bytes| self.order.u64(bytes))
    }

    /// The next `count` bytes.
    // spirit-level: allow(exact-units-plain-number) the length of a slice, which `get` takes as a usize
    pub(crate) fn bytes(&mut self, count: usize) -> Option<&'b [u8]> {
        let (value, left) = self.left.split_at_checked(count)?;
        self.left = left;
        Some(value)
    }
}
