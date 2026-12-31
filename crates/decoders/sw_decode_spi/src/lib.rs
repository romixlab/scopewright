//! SPI transfers decoded from logic lines (SPI-1): chip select, clock and data in every mode and word size.
//!
//! A transfer lasts while chip select is asserted; without that line, until the clock pauses. Each word tells its time, how
//! many bits it has and which of them are not known. Short pulses are taken out before, by [sw_lines].

#![no_std]

extern crate alloc;

mod params;
mod transfer;
mod wire;

pub use params::{LineFilter, ParamsError, SpiMode, SpiParams};

use crate::wire::Wire;
use alloc::boxed::Box;
use alloc::string::ToString as _;
use sw_decode_api::{About, BadParams, DecoderKind, ItemType, Line, Port};
use sw_items::spi::SPI_TRANSFER_PATH;
use sw_lines::{LINES, NOTES, OverLines};

/// The output: one item for each transfer.
pub const TRANSFERS: Port = Port::linked("transfers", ItemType::of(&sw_items::ITEMS, SPI_TRANSFER_PATH));

/// The lines it reads, in the order of the bits of its input.
pub static SPI_LINES: [Line; 4] = [
    Line {
        name: "cs",
        description: "Chip select. Without it a transfer ends where the clock pauses.",
        needed: false,
    },
    Line { name: "sck", description: "The clock.", needed: true },
    Line {
        name: "mosi",
        description: "Data from the controller to the chip.",
        needed: false,
    },
    Line {
        name: "miso",
        description: "Data from the chip to the controller.",
        needed: false,
    },
];

static INPUTS: [Port; 1] = [LINES];
static OUTPUTS: [Port; 2] = [TRANSFERS, NOTES];

/// The decoder, as the app and the worker link it.
pub static DECODER: DecoderKind = DecoderKind::linked(
    About::linked(
        ("spi", "SPI"),
        "Transfers of an SPI bus with the time of each word, from logic lines.",
        (&INPUTS, &OUTPUTS),
    )
    .reading_lines(&SPI_LINES),
    params::params,
    |params| {
        let params = params::read(params).map_err(|error| BadParams(error.to_string()))?;
        Ok(Box::new(OverLines::new(&SPI_LINES, params.setup(), Wire::new(params))))
    },
);
