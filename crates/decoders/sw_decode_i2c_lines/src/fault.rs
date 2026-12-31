//! What went wrong with a transaction, and how it is said.

use core::fmt;
use sw_items::i2c::{PART_BYTES_MAX, PARTS_MAX};

/// Bits on the bus for a byte: its own, and the acknowledge.
const BITS: u8 = 9;

/// Which byte on the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Byte {
    /// The address with the direction, or the upper half of a 10-bit address.
    Address,
    /// The lower half of a 10-bit address.
    LowAddress,
    /// The n-th byte of data, from 1.
    Data(u16),
}

/// A byte of a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    /// The part, from 0.
    pub(crate) part: usize,
    pub(crate) byte: Byte,
}

/// What ends a transaction, or goes on with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Stop,
    /// A repeated start.
    Start,
}

/// Why a transaction is not whole, or not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    /// SDA was neither 0 nor 1 when the bit after `read` others was read.
    UnknownBit { place: Place, read: u8 },
    /// SCL was neither 0 nor 1.
    UnknownClock { place: Place },
    /// `mark` came inside a byte, after `read` bits of it.
    Cut { mark: Mark, place: Place, read: u8 },
    /// `mark` came right after the start.
    NoAddress { mark: Mark },
    /// Only the upper half of a 10-bit address was sent.
    HalfAddress { is_refused: bool },
    /// A 10-bit read that no write with the whole address came before.
    ReadOfHalf,
    /// A part has more bytes than an item holds.
    LongPart { part: usize },
    /// It has more parts than an item holds.
    ManyParts,
    /// Samples are missing before the stop.
    Gap,
    /// Nothing was recorded after this.
    End,
}

impl fmt::Display for Mark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stop => "stop",
            Self::Start => "repeated start",
        })
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let part = self.part.saturating_add(1);
        match self.byte {
            Byte::Address => write!(f, "the address of part {part}"),
            Byte::LowAddress => write!(f, "the lower address byte of part {part}"),
            Byte::Data(nth) => write!(f, "byte {nth} of part {part}"),
        }
    }
}

/// Says which bit of the byte at `place` is not known, after `read` others were read.
fn unknown_bit(f: &mut fmt::Formatter<'_>, place: Place, read: u8) -> fmt::Result {
    // the highest bit comes first
    match (BITS - 1).checked_sub(read.saturating_add(1)) {
        Some(bit) => write!(f, "SDA is not known at bit {bit} of {place}"),
        None => write!(f, "SDA is not known at the acknowledge of {place}"),
    }
}

/// What is wrong with a 10-bit address whose upper half came alone.
const fn half_address(is_refused: bool) -> &'static str {
    if is_refused {
        "the upper half of a 10-bit address was not acknowledged"
    } else {
        "only the upper half of a 10-bit address was sent"
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownBit { place, read } => unknown_bit(f, *place, *read),
            Self::UnknownClock { place } => write!(f, "SCL is not known in {place}"),
            Self::Cut { mark, place, read } => write!(f, "a {mark} came after {read} of the {BITS} bits of {place}"),
            Self::NoAddress { mark } => write!(f, "a {mark} came right after the start"),
            Self::HalfAddress { is_refused } => f.write_str(half_address(*is_refused)),
            Self::ReadOfHalf => f.write_str("a 10-bit read without its whole address before it"),
            Self::LongPart { part } => {
                write!(f, "part {} has more than {PART_BYTES_MAX} bytes: the rest is left out", part.saturating_add(1))
            }
            Self::ManyParts => write!(f, "it has more than {PARTS_MAX} parts: the rest is left out"),
            Self::Gap => f.write_str("samples are missing before its stop"),
            Self::End => f.write_str("the recording ends before its stop"),
        }
    }
}
