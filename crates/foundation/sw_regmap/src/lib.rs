//! Register maps of chips as data: registers, bit fields, enumerations and scaling, read by decoders and by the
//! register editor.
//!
//! A [RegisterMap] lists what a chip holds: each [Register] with its address, its width and how its value reads, and
//! each [Command] the chip takes. [Register::text] writes a value as a person reads it: `3.700 V`, `SCD, CUV`. [MAPS]
//! holds every map the app has; [BQ769X2] is the one of Texas Instruments' battery monitors.
//!
//! A [RegisterMap] is static. [ChipMap] is the wider form a file can fill as well: one to four bytes in either order,
//! register addresses of one or two bytes, a divisor and a check of the chip. Whatever takes any map takes that one.

#![no_std]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod addresses;
mod bq769x2;
mod chip_map;
#[cfg(feature = "std")]
pub mod file;
mod limits;
mod map;
mod text;

pub use bq769x2::BQ769X2;
pub use chip_map::{
    AddressStep, AddressWidth, ByteOrder, ChipCheck, ChipField, ChipMap, ChipRegister, ChipScale, ChipValue, ExpectedByte, RegisterGroup,
    RegisterWidth, Text,
};
pub use limits::{
    CHECK_BYTES_MAX, DECIMALS_MAX, DESCRIPTION_MAX, GROUPS_MAX, MapError, MapFault, MapPlace, NAME_MAX, REGISTERS_MAX, STRETCHES_MAX,
    UNIT_MAX, VALUES_MAX,
};
pub use map::{Access, Check, Command, Field, Group, Register, RegisterMap, Scale, Value, Width};

/// Every register map of the app, each under its own id.
pub static MAPS: &[&RegisterMap] = &[&BQ769X2];

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_items as _;
