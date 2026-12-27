//! What a map may hold, and the first thing about one that is wrong.

use crate::chip_map::{ChipCheck, ChipField, ChipMap, ChipRegister, ChipValue, RegisterGroup};
use alloc::collections::BTreeSet;
use core::fmt;

/// Most registers of one map.
pub const REGISTERS_MAX: usize = 4_096;
/// Most groups of one map.
pub const GROUPS_MAX: usize = 256;
/// Most stretches of addresses of one group.
pub const STRETCHES_MAX: usize = 64;
/// Most names of values of one field.
pub const VALUES_MAX: usize = 64;
/// Most bytes of each part of a chip's check.
pub const CHECK_BYTES_MAX: usize = 16;
/// Longest id, name of a chip, register, field, group or value, in bytes.
pub const NAME_MAX: usize = 64;
/// Longest description, in bytes.
pub const DESCRIPTION_MAX: usize = 256;
/// Longest unit, in bytes.
pub const UNIT_MAX: usize = 16;
/// Most digits after the decimal point.
pub const DECIMALS_MAX: u8 = 9;

/// What is wrong with a map, and where in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapError {
    /// The part of the map.
    pub place: MapPlace,
    /// What is wrong there.
    pub fault: MapFault,
}

/// A part of a map; the numbers are places in its lists, from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapPlace {
    /// The map itself: its id, chip, description, address or the length of its lists.
    Map,
    /// The check of the chip.
    Check,
    /// The group at this place.
    Group(usize),
    /// The register at this place.
    Register(usize),
    /// The field at the second place, of the register at the first.
    Field(usize, usize),
}

/// What can be wrong with a part of a map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapFault {
    /// A name or an id is empty.
    NoName,
    /// A text is longer than its limit.
    TooLong,
    /// A list holds more than its limit, or nothing where something is needed.
    Count,
    /// An address is none the chip can have.
    Address,
    /// A register begins before the one ahead of it ends, or they do not rise.
    Overlap,
    /// Another register of the map has the name.
    SameName,
    /// The number is divided by 0.
    DivideByZero,
    /// More digits after the point than [DECIMALS_MAX].
    Decimals,
    /// A field lies outside its register, or its fields do not fall; or a register has a width no register has.
    Bits,
    /// It is of a kind this version of the app does not know.
    Unknown,
}

impl fmt::Display for MapFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoName => "a name is empty",
            Self::TooLong => "a text is too long",
            Self::Count => "too many or too few entries",
            Self::Address => "an address the chip cannot have",
            Self::Overlap => "it overlaps the register before it, or stands before it",
            Self::SameName => "another register has this name",
            Self::DivideByZero => "it is divided by 0",
            Self::Decimals => "too many digits after the point",
            Self::Bits => "a field lies outside the register or overlaps the one before it",
            Self::Unknown => "it is of a kind this version does not know",
        })
    }
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.place {
            MapPlace::Map => write!(f, "the map: {}", self.fault),
            MapPlace::Check => write!(f, "the check of the chip: {}", self.fault),
            MapPlace::Group(at) => write!(f, "group {}: {}", at + 1, self.fault),
            MapPlace::Register(at) => write!(f, "register {}: {}", at + 1, self.fault),
            MapPlace::Field(register, at) => write!(f, "field {} of register {}: {}", at + 1, register + 1, self.fault),
        }
    }
}

impl core::error::Error for MapError {}

/// `Err` with `fault` unless `holds`.
fn hold(holds: bool, fault: MapFault) -> Result<(), MapFault> {
    if holds { Ok(()) } else { Err(fault) }
}

fn name(text: &str) -> Result<(), MapFault> {
    hold(!text.is_empty(), MapFault::NoName)?;
    hold(text.len() <= NAME_MAX, MapFault::TooLong)
}

fn description(text: &str) -> Result<(), MapFault> {
    hold(text.len() <= DESCRIPTION_MAX, MapFault::TooLong)
}

impl ChipMap {
    /// Holds a map from outside to the limits and to what the rest of the app relies on.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong, with its place.
    pub fn check_limits(&self) -> Result<(), MapError> {
        let at = |place| move |fault| MapError { place, fault };
        self.itself().map_err(at(MapPlace::Map))?;
        self.check.iter().try_for_each(checked).map_err(at(MapPlace::Check))?;
        for (place, group) in self.groups.iter().enumerate() {
            grouped(group).map_err(at(MapPlace::Group(place)))?;
        }
        let mut names = BTreeSet::new();
        let mut free = 0;
        for (place, register) in self.registers.iter().enumerate() {
            free = self.register_after(register, free).map_err(at(MapPlace::Register(place)))?;
            hold(names.insert(&*register.name), MapFault::SameName).map_err(at(MapPlace::Register(place)))?;
            let mut above = register.width.bits();
            for (nth, field) in register.fields().iter().enumerate() {
                above = field_below(field, above).map_err(at(MapPlace::Field(place, nth)))?;
            }
        }
        Ok(())
    }

    fn itself(&self) -> Result<(), MapFault> {
        name(&self.id)?;
        name(&self.chip)?;
        description(&self.description)?;
        hold(self.address.is_none_or(|address| address < 0x80), MapFault::Address)?;
        hold((1..=REGISTERS_MAX).contains(&self.registers.len()), MapFault::Count)?;
        hold(self.groups.len() <= GROUPS_MAX, MapFault::Count)
    }

    /// Holds `register` to its limits; it must not begin before the address `free`. The first address after it.
    fn register_after(&self, register: &ChipRegister, free: u32) -> Result<u32, MapFault> {
        name(&register.name)?;
        description(&register.description)?;
        let first = u32::from(register.address);
        hold(first >= free, MapFault::Overlap)?;
        let after = first + u32::from(self.addresses_of(register));
        hold(after <= u32::from(self.register_address.highest()) + 1, MapFault::Address)?;
        match &register.value {
            ChipValue::Number(scale) => {
                hold(scale.divide != 0, MapFault::DivideByZero)?;
                hold(scale.decimals <= DECIMALS_MAX, MapFault::Decimals)?;
                hold(scale.unit.len() <= UNIT_MAX, MapFault::TooLong)?;
            }
            ChipValue::Bits(fields) => hold(!fields.is_empty(), MapFault::Count)?,
        }
        Ok(after)
    }
}

fn checked(check: &ChipCheck) -> Result<(), MapFault> {
    hold(check.ask.len() <= CHECK_BYTES_MAX, MapFault::Count)?;
    hold(check.from.len() <= CHECK_BYTES_MAX, MapFault::Count)?;
    hold((1..=CHECK_BYTES_MAX).contains(&check.expect.len()), MapFault::Count)?;
    // a bit that does not count and must be 1 could never be met
    hold(check.expect.iter().all(|byte| byte.value & !byte.mask == 0), MapFault::Bits)
}

fn grouped(group: &RegisterGroup) -> Result<(), MapFault> {
    name(&group.name)?;
    hold((1..=STRETCHES_MAX).contains(&group.stretches.len()), MapFault::Count)?;
    hold(group.stretches.iter().all(|(first, last)| first <= last), MapFault::Address)
}

/// Holds `field` to its limits and below the bit `above`; its lowest bit.
fn field_below(field: &ChipField, above: u16) -> Result<u16, MapFault> {
    name(&field.name)?;
    description(&field.description)?;
    hold(u16::from(field.high) < above && field.low <= field.high, MapFault::Bits)?;
    let values = 1u64 << (field.high - field.low + 1);
    hold(field.values.len() <= VALUES_MAX && field.values.len() as u64 <= values, MapFault::Count)?;
    field.values.iter().try_for_each(|value| name(value))?;
    Ok(field.low.into())
}
