//! USB Power Delivery: messages and their data objects decoded from raw frames.
//!
//! The input is the log of a device's PD controller: every frame it heard or sent, and the resets. Each message
//! becomes one item with its receipt folded in, so a talk reads as offer, request, answer. What a request means
//! depends on the offers before it, so the decoder keeps the last list of each connector.

#![no_std]

extern crate alloc;

mod bits;
mod frame;
mod messages;
mod parts;
mod port;
mod request;
mod supply;

use crate::messages::Messages;
use alloc::boxed::Box;
use sw_decode_api::{About, BadParams, DecoderKind, ItemType, Port, no_params};
use sw_items::pd::PD_MESSAGE_PATH;

/// The input: the frames of the CC wire, as Portwright logs them.
pub const FRAMES: Port = Port::linked("frames", ItemType::linked("portwright_api", "PdRecord"));
/// The output: one item per message.
pub const MESSAGES: Port = Port::linked("messages", ItemType::linked(sw_items::ITEMS_CRATE, PD_MESSAGE_PATH));

static INPUTS: [Port; 1] = [FRAMES];
static OUTPUTS: [Port; 1] = [MESSAGES];

/// The decoder, as the app and the worker link it.
pub static DECODER: DecoderKind = DecoderKind::linked(
    About::linked(
        ("usb-pd", "USB Power Delivery"),
        "Messages of USB Power Delivery with their data objects, from the frames a device heard.",
        (&INPUTS, &OUTPUTS),
    ),
    no_params,
    |params| {
        if params.is_empty() {
            Ok(Box::new(Messages::default()))
        } else {
            Err(BadParams("it takes none".into()))
        }
    },
);

// The edges of the crate map; an `as _` goes once code names the crate.
use portwright_api as _;
use sw_items as _;
