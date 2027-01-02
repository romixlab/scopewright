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
use ww_si::Bytes;

/// What every file begins with.
pub(crate) const MAGIC: &[u8] = b"GHDLwave\n";

/// The bytes behind the name of most sections, which say nothing.
const FILLER: Bytes<u64> = Bytes::new(4);

/// Which byte of a number comes first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Order {
    #[default]
    Little,
    Big,
}

impl Order {
    /// The bytes of the next number, the lowest first.
    fn lowest_first<const LENGTH: usize>(self, cursor: &mut Cursor<'_>) -> Result<[u8; LENGTH], Fault> {
        let mut bytes = cursor.array()?;
        if self == Self::Big {
            bytes.reverse();
        }
        Ok(bytes)
    }

    /// The next number, which `of` makes of its bytes and which is not below zero.
    fn natural<S, N: TryFrom<S>, const LENGTH: usize>(self, cursor: &mut Cursor<'_>, of: fn([u8; LENGTH]) -> S) -> Result<N, Fault> {
        let number = of(self.lowest_first(cursor)?);
        N::try_from(number).ok().ok_or(Fault::Damaged)
    }

    /// A count: a number of four bytes that is not below zero.
    fn count(self, cursor: &mut Cursor<'_>) -> Result<u32, Fault> {
        self.natural(cursor, i32::from_le_bytes)
    }

    /// A time: a number of eight bytes that is not below zero.
    fn time(self, cursor: &mut Cursor<'_>) -> Result<u64, Fault> {
        self.natural(cursor, i64::from_le_bytes)
    }

    /// A real number.
    fn real(self, cursor: &mut Cursor<'_>) -> Result<f64, Fault> {
        self.lowest_first(cursor).map(f64::from_le_bytes)
    }
}
