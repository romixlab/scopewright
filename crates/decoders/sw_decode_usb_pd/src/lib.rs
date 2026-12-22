//! USB Power Delivery: messages and their data objects decoded from raw frames.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, NotAnItem, Output, Port, no_params};
use ww_si::Count;
use ww_si::units::Item;

/// The input: the frames of the CC wire, as Portwright logs them.
pub const FRAMES: Port = Port {
    name: "frames",
    item: ItemType { krate: "portwright_api", path: "PdRecord" },
};
/// The output: one item per message.
pub const MESSAGES: Port = Port {
    name: "messages",
    item: ItemType { krate: "sw_items", path: "pd::PdMessage" },
};

/// The decoder, as the app and the worker link it.
pub static DECODER: DecoderKind = DecoderKind {
    about: About {
        id: "usb-pd",
        name: "USB Power Delivery",
        description: "Messages of USB Power Delivery with their data objects, from the frames a device heard.",
        inputs: &[FRAMES],
        outputs: &[MESSAGES],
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
use portwright_api as _;
use sw_items as _;
