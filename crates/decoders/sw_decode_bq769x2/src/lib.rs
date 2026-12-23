//! Texas Instruments BQ76952 battery monitor, of the BQ769x2 family: direct commands and subcommands decoded from I2C transactions.
//!
//! The decoder reads the calls to the chip's factory address, 0x08, and writes an item per register read or written,
//! with its name and its value in words from the map [BQ769X2](sw_regmap::BQ769X2). It follows the chip's own rules:
//!
//! - The register address stays where the last access left it, so a read alone goes on from there.
//! - A subcommand is a number written to 0x3E; its data goes through the 32 bytes from 0x40, their checksum and length
//!   through 0x60. Written, Control Status (0x00) takes the number too. The items name the subcommand, and the checksum is checked when all it covers was seen.
//!
//! It does not know the CRC mode some parts of the family start in: there the checksums read as data.

#![no_std]

extern crate alloc;

mod access;
mod messages;

use alloc::boxed::Box;
use messages::Messages;
use sw_decode_api::{About, BadParams, DecoderKind, ItemType, Port, no_params};

/// The input: the transactions of one I2C bus.
pub const TRANSACTIONS: Port = Port {
    name: "transactions",
    item: ItemType { krate: "sw_items", path: "I2cCall" },
};
/// The output: one item per register read or written.
pub const ACCESSES: Port = Port {
    name: "accesses",
    item: ItemType { krate: "sw_items", path: "registers::RegisterAccess" },
};

/// The decoder, as the app and the worker link it.
pub static DECODER: DecoderKind = DecoderKind {
    about: About {
        id: "bq769x2",
        name: "TI BQ76952",
        description: "Direct commands and subcommands of the BQ76952 battery monitor, from the I2C transactions with the chip.",
        inputs: &[TRANSACTIONS],
        outputs: &[ACCESSES],
    },
    params: no_params,
    make: |params| {
        if params.is_empty() {
            Ok(Box::new(Messages::default()))
        } else {
            Err(BadParams("it takes none".into()))
        }
    },
};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_items as _;
use sw_regmap as _;
