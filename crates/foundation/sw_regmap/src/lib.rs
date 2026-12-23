//! Register maps of chips as data: registers, bit fields, enumerations and scaling, read by decoders and by the
//! register editor.
//!
//! A [RegisterMap] lists what a chip holds: each [Register] with its address, its width and how its value reads, and
//! each [Command] the chip takes. [Register::text] writes a value as a person reads it: `3.700 V`, `SCD, CUV`. [MAPS]
//! holds every map the app knows; [BQ769X2] is the one of Texas Instruments' battery monitors.

#![no_std]

extern crate alloc;

mod bq769x2;
mod map;
mod text;

pub use bq769x2::BQ769X2;
pub use map::{Access, Command, Field, Group, Register, RegisterMap, Scale, Value, Width};

/// Every register map, each under its own id.
pub static MAPS: &[&RegisterMap] = &[&BQ769X2];

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_items as _;
