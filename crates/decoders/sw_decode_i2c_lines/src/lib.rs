//! I2C transactions decoded from logic lines (DEC-9): starts and stops, addresses, bytes and who acknowledged.
//!
//! Each transaction is one [I2cCall](sw_items::i2c::I2cCall), from its start to its stop, with a part for each repeated
//! start: the item of the tracks of I2C calls, so a decoder of a chip reads both. A call names one chip and one outcome, so
//! a repeated start begins a new call where it addresses another chip, or follows a byte that nobody acknowledged.
//!
//! Short pulses are taken out before, by [sw_lines]. A bit is the level SDA had for most of the time SCL was high, and it
//! counts once SCL fell: a start or stop comes before that. How long SCL is low does not matter, so a stretched clock is no
//! error.

#![no_std]

extern crate alloc;

mod call;
mod fault;
mod params;
mod transactions;
mod wire;

pub use params::{I2cParams, ParamsError};

use crate::wire::Wire;
use alloc::boxed::Box;
use alloc::string::ToString as _;
use sw_decode_api::{About, BadParams, DecoderKind, ItemType, Line, Port};
use sw_items::i2c::I2C_CALL_PATH;
use sw_lines::{LINES, NOTES, OverLines};

/// The output: one item for each transaction.
pub const TRANSACTIONS: Port = Port::linked("transactions", ItemType::of(&sw_items::ITEMS, I2C_CALL_PATH));

/// The lines it reads, in the order of the bits of its input.
pub static I2C_LINES: [Line; 2] = [
    Line { name: "scl", description: "The clock.", needed: true },
    Line { name: "sda", description: "The data.", needed: true },
];

static INPUTS: [Port; 1] = [LINES];
static OUTPUTS: [Port; 2] = [TRANSACTIONS, NOTES];

/// The decoder, as the app and the worker link it.
pub static DECODER: DecoderKind = DecoderKind::linked(
    About::linked(
        ("i2c", "I2C"),
        "Transactions of an I2C bus with their addresses, bytes and acknowledges, from logic lines.",
        (&INPUTS, &OUTPUTS),
    )
    .reading_lines(&I2C_LINES),
    params::params,
    |params| {
        let params = I2cParams::read(params).map_err(|error| BadParams(error.to_string()))?;
        Ok(Box::new(OverLines::new(&I2C_LINES, params.setup(), Wire::new(params))))
    },
);
