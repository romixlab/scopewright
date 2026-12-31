//! UART characters decoded from a logic line (DEC-9): one [ww_uart::RxChunk] for each, as a UART of a device gives them.
//!
//! Time starts anew at the falling edge of every start bit, and each bit is the majority of seven points around its middle:
//! so a baud rate that is some percent off, and edges that jitter, do no harm. Short pulses are taken out before, by
//! [sw_lines]. A character with a level that is not known is left out and counted on the track of notes, never guessed.

#![no_std]

extern crate alloc;

mod character;
mod items;
mod params;
mod wire;

pub use items::{CHARACTERS, UartItems};
pub use params::{ParamsError, Parity, StopBits, UartParams};

use crate::wire::Wire;
use alloc::boxed::Box;
use alloc::string::ToString as _;
use sw_decode_api::{About, BadParams, DecoderKind, Line, Port};
use sw_lines::{LINES, NOTES, OverLines};

/// The name of its line.
pub(crate) const RX_NAME: &str = "rx";

/// The line it reads. A link has one for each direction, and a decoder reads one of them.
pub static UART_LINES: [Line; 1] = [Line {
    name: RX_NAME,
    description: "The data, in the direction to read.",
    needed: true,
}];

static INPUTS: [Port; 1] = [LINES];
static OUTPUTS: [Port; 2] = [CHARACTERS, NOTES];

/// The decoder, as the app and the worker link it.
pub static DECODER: DecoderKind = DecoderKind::linked(
    About::linked(
        ("uart", "UART"),
        "Characters of a UART with their line errors, from a logic line.",
        (&INPUTS, &OUTPUTS),
    )
    .reading_lines(&UART_LINES),
    params::params,
    |params| {
        let params = UartParams::read(params).map_err(|error| BadParams(error.to_string()))?;
        Ok(Box::new(OverLines::new(&UART_LINES, params.setup(), Wire::new(params))))
    },
);
