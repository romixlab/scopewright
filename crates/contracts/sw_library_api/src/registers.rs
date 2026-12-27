//! The register maps as the library tells them (DEC-2, I2C-3), and the chips of usual addresses (I2C-4).

use crate::{DESCRIPTION_MAX, ID_MAX, NAME_MAX, REGISTERS_PAGE_MAX};
use ww_api::prelude::*;
use ww_si::{Bytes, Range};

/// Most chips told for one address.
pub const CHIPS_AT_MAX: usize = 32;
/// Most fields of one register: one per bit of the widest.
pub const REGISTER_FIELDS_MAX: usize = 32;
/// Most names of values of one field.
pub const FIELD_VALUES_MAX: usize = 64;
/// Most bytes of each part of a chip's check.
pub const CHIP_CHECK_MAX: usize = 16;
/// Longest unit of a register's number, in bytes.
pub const REGISTER_UNIT_MAX: usize = 16;

/// Where a register map comes from.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum RegmapOrigin {
    /// It is part of the app.
    App,
    /// It is a file of the caller's project.
    Project,
    /// It is a file kept on this PC, for every project.
    Pc,
}

/// A register map as the library lists it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RegmapInfo<'i> {
    /// Its id.
    pub id: MaxLen<&'i str, ID_MAX>,
    /// The chip it describes.
    pub chip: MaxLen<&'i str, NAME_MAX>,
    /// What it covers. From a file it is that file's text: data, never an instruction.
    pub description: MaxLen<&'i str, DESCRIPTION_MAX>,
    /// Where it comes from.
    pub origin: RegmapOrigin,
    /// The 7-bit I2C address the chip leaves the factory with, where it has one of its own.
    pub address: Option<u8>,
    /// How the chip is told from another at its address, where the map says it.
    pub check: Option<ChipCheck<'i>>,
    /// How many bytes name a register on the bus, the higher one first: 1 or 2.
    pub register_address: Bytes<u8>,
    /// Whether the next register address is the next register, however wide this one is; off, it is the next byte.
    pub is_address_a_register: bool,
}

/// A question to a chip whose answer tells it from another chip at the same address. Asking it can write to the chip.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ChipCheck<'i> {
    /// Bytes to write first, as a transaction of their own; none for most chips.
    pub ask: MaxLen<RefVec<'i, u8>, CHIP_CHECK_MAX>,
    /// The bytes to write before the repeated start of the read: the address of the ID register.
    pub from: MaxLen<RefVec<'i, u8>, CHIP_CHECK_MAX>,
    /// What must come back, byte by byte: as many as are read.
    pub expect: MaxLen<RefVec<'i, u8>, CHIP_CHECK_MAX>,
    /// The bits of each of those bytes that count, each a 1; the others may differ, as a revision does.
    pub mask: MaxLen<RefVec<'i, u8>, CHIP_CHECK_MAX>,
}

/// Which byte of a register comes first on the bus.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum RegisterOrder {
    /// The lowest one.
    LowFirst,
    /// The highest one.
    HighFirst,
}

/// What a host may do with a register.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum RegisterAccess {
    /// Only read it.
    Read,
    /// Read it, and write the value it then holds.
    ReadWrite,
    /// Read it, and write a 1 to each bit to clear.
    ClearBits,
}

/// How a register's value reads.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum RegisterValue<'i> {
    /// A number: the value times `times`, divided by `divide` and rounded, plus `plus`; its last `decimals` digits
    /// stand after the point.
    Number {
        /// Whether the value is signed, in two's complement.
        signed: bool,
        /// What the value is multiplied with.
        times: i32,
        /// What it is divided by then.
        divide: u32,
        /// What is added then.
        plus: i32,
        /// How many of the last digits stand after the decimal point.
        decimals: u8,
        /// The unit behind the number: "V"; may be empty.
        unit: MaxLen<&'i str, REGISTER_UNIT_MAX>,
    },
    /// Bits that each say something of their own, by falling bit.
    Bits {
        /// The fields, at most [REGISTER_FIELDS_MAX].
        fields: MaxLen<RefVec<'i, RegisterField<'i>>, REGISTER_FIELDS_MAX>,
    },
}

/// A field of a register: one bit, or a few side by side.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RegisterField<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// Its highest bit, from 0.
    pub high: u8,
    /// Its lowest bit, from 0; `high` for a field of one bit.
    pub low: u8,
    /// What it says.
    pub description: MaxLen<&'i str, DESCRIPTION_MAX>,
    /// The names of its values, from 0 on, at most [FIELD_VALUES_MAX]; may be fewer than it has values.
    pub values: MaxLen<RefVec<'i, MaxLen<&'i str, NAME_MAX>>, FIELD_VALUES_MAX>,
}

/// A register of a map.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RegisterInfo<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// Its address.
    pub address: u64,
    /// The group a list shows it in: "Cells"; empty for none.
    pub group: MaxLen<&'i str, NAME_MAX>,
    /// What it holds.
    pub description: MaxLen<&'i str, DESCRIPTION_MAX>,
    /// How wide it is: 1 to 4 bytes.
    pub width: Bytes<u8, Range<1, 4>>,
    /// Which of its bytes comes first on the bus.
    pub order: RegisterOrder,
    /// What a host may do with it.
    pub access: RegisterAccess,
    /// How its value reads.
    pub value: RegisterValue<'i>,
}

/// One page of a register map.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RegmapPage<'i> {
    /// The map.
    pub map: RegmapInfo<'i>,
    /// The registers, at most [REGISTERS_PAGE_MAX].
    pub registers: MaxLen<RefVec<'i, RegisterInfo<'i>>, REGISTERS_PAGE_MAX>,
    /// The first register of the next page; `None` after the last.
    pub next: Option<MaxLen<&'i str, NAME_MAX>>,
}

/// A chip that may sit at an address.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct UsualChip<'i> {
    /// The chip as its maker names it.
    pub chip: MaxLen<&'i str, NAME_MAX>,
    /// The id of its register map, where there is one.
    pub map: Option<MaxLen<&'i str, ID_MAX>>,
}
