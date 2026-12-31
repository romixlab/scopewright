//! UART characters decoded from a logic line (DEC-9): the line it reads and its parameters.
//!
//! TODO(DEC-9): the decoder over [sw_lines::OverLines], one `ww_uart::RxChunk` for each character.

#![no_std]

extern crate alloc;

mod params;

pub use params::{ParamsError, Parity, StopBits, UartParams};
use sw_decode_api::Line;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_items as _;
use sw_lines as _;
use ww_uart as _;

/// The line it reads. A link has one for each direction, and a decoder reads one of them.
pub static UART_LINES: [Line; 1] = [Line {
    name: "rx",
    description: "The data, in the direction to read.",
    needed: true,
}];
