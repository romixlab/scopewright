//! GHW files, the waveforms that GHDL writes of a VHDL simulation, read in pieces.
//!
//! A file is sections that begin with four letters: the texts (`STR`), the types (`TYP`), the scopes with their signals
//! (`HIE`), all values at a time (`SNP`) and the changes behind it (`CYC`). Its end has a table of them (`DIR`, `TAI`). Times
//! are femtoseconds.
//!
//! Every scalar part of a signal has a number: each bit of a vector, each field of a record. The sections of values know
//! only the numbers. So a vector of `std_logic` is put together of its bits, and has one value an instant.
//!
//! [Head] reads up to the first values. [Changes] reads those and hands each change to a [Keep](crate::keep::Keep).
//!
//! The layout is taken from files and from descriptions by others, not from the sources of GHDL.

mod changes;
mod head;
mod names;
mod parts;
mod texts;
mod types;

pub use changes::Changes;
pub use head::{Head, HeadError};

use crate::bytes::{Cursor, Fault};

/// What every file begins with.
pub(crate) const MAGIC: &[u8] = b"GHDLwave\n";

/// Which byte of a number comes first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Order {
    #[default]
    Little,
    Big,
}

impl Order {
    /// A count: a number of four bytes that is not below zero.
    fn count(self, cursor: &mut Cursor<'_>) -> Result<u32, Fault> {
        let bytes = cursor.array()?;
        let count = match self {
            Self::Little => i32::from_le_bytes(bytes),
            Self::Big => i32::from_be_bytes(bytes),
        };
        u32::try_from(count).ok().ok_or(Fault::Damaged)
    }

    /// A time: a number of eight bytes that is not below zero.
    fn time(self, cursor: &mut Cursor<'_>) -> Result<u64, Fault> {
        let bytes = cursor.array()?;
        let time = match self {
            Self::Little => i64::from_le_bytes(bytes),
            Self::Big => i64::from_be_bytes(bytes),
        };
        u64::try_from(time).ok().ok_or(Fault::Damaged)
    }

    /// A real number.
    fn real(self, cursor: &mut Cursor<'_>) -> Result<f64, Fault> {
        let bytes = cursor.array()?;
        Ok(match self {
            Self::Little => f64::from_le_bytes(bytes),
            Self::Big => f64::from_be_bytes(bytes),
        })
    }
}
