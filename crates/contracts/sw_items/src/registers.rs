//! Accesses of a chip's registers, as the register decoders write them (DEC-2).
//!
//! The payload is a [RegisterAccess] in shrink_wrap bytes. It holds the name and the text of the value, so a tape
//! reads the same when the chip's register map has changed since.

use ww_api::prelude::*;

/// The path of an access' type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const REGISTER_ACCESS_PATH: &str = "registers::RegisterAccess";

/// Longest name of a register or command, in bytes.
pub const NAME_MAX: usize = 64;
/// Most bytes one access moves, as many as one part of an I2C transaction.
pub const DATA_MAX: usize = crate::i2c::PART_BYTES_MAX;
/// Longest text of a value, in bytes.
pub const TEXT_MAX: usize = 256;
/// Longest text of what was wrong, in bytes.
pub const PROBLEM_MAX: usize = 128;

/// One access of a chip's registers, or a command sent to it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RegisterAccess<'i> {
    /// Which way the bytes went.
    pub direction: Direction,
    /// What `address` counts.
    pub space: Space,
    /// The register's address or the command's number; none when the bus did not show it.
    pub address: Option<u16>,
    /// Its name in the chip's register map; none for what the map does not know.
    pub name: Option<MaxLen<&'i str, NAME_MAX>>,
    /// The bytes moved, in bus order, without the address; none for a command alone or an access that failed.
    pub data: MaxLen<RefVec<'i, u8>, DATA_MAX>,
    /// What the bytes say, for a person: "3.700 V"; none when the map does not tell.
    pub text: Option<MaxLen<&'i str, TEXT_MAX>>,
    /// What was wrong with the access; none when nothing was.
    pub problem: Option<MaxLen<&'i str, PROBLEM_MAX>>,
}

/// Which way the bytes of an access went.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Direction {
    /// From the chip.
    Read,
    /// To the chip.
    Write,
}

/// What the address of an access counts.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Space {
    /// The chip's registers.
    Register,
    /// The chip's commands, reached through a few of its registers.
    Command,
}
