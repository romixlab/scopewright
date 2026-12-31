//! The decoder worker: a process here or on another machine that runs decoders, so a bad packet ends one worker,
//! not the session.
//!
//! The program `sw_worker` serves one decoder of [DECODERS] over its standard input and output ([sw_link::serve]). The
//! app looks for it beside its own program and runs decoders in the app where there is none.

use sw_decode_api::DecoderKind;

/// The decoders the worker runs: those the app links.
pub static DECODERS: &[&DecoderKind] = &[
    &sw_decode_bq769x2::DECODER,
    &sw_decode_i2c_lines::DECODER,
    &sw_decode_net::DECODER,
    &sw_decode_spi::DECODER,
    &sw_decode_uart_lines::DECODER,
    &sw_decode_usb_pd::DECODER,
];

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_decode_api as _;
use sw_decode_bq769x2 as _;
use sw_decode_dbc as _;
use sw_decode_usb_pd as _;
use sw_items as _;
use sw_link as _;
use sw_process as _;
use sw_script_process as _;
use sw_script_rhai as _;
