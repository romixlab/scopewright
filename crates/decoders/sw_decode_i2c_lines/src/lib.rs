//! I2C transactions decoded from logic lines (DEC-9): the lines it reads and its parameters.
//!
//! TODO(DEC-9): the decoder over [sw_lines::OverLines], one `sw_items::I2cCall` for each transaction.

#![no_std]

extern crate alloc;

mod params;

pub use params::{I2cParams, ParamsError};
use sw_decode_api::Line;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_items as _;
use sw_lines as _;

/// The lines it reads, in the order of the bits of its input.
pub static I2C_LINES: [Line; 2] = [
    Line { name: "scl", description: "The clock.", needed: true },
    Line { name: "sda", description: "The data.", needed: true },
];
