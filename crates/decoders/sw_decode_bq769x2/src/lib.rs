//! Texas Instruments BQ769x2 battery monitors: direct commands and subcommands decoded from I2C transactions.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, NotAnItem, Output, Port, no_params};
use ww_si::Count;
use ww_si::units::Item;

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
        name: "TI BQ769x2",
        description: "Direct commands and subcommands of BQ769x2 battery monitors, from the I2C transactions with the chip.",
        inputs: &[TRANSACTIONS],
        outputs: &[ACCESSES],
    },
    params: no_params,
    make: |params| {
        if params.is_empty() {
            Ok(Box::new(Messages))
        } else {
            Err(BadParams("it takes none".into()))
        }
    },
};

/// The decoder at work.
struct Messages;

impl Decoder for Messages {
    fn feed(&mut self, _input: Input<'_>, _out: &mut dyn Output) -> Result<(), NotAnItem> {
        Ok(())
    }

    fn gap(&mut self, _port: &'static str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_items as _;
use sw_regmap as _;
