//! The decoder contract: the tracks a decoder reads and writes, its parameters, and the messages between a decoder
//! host and a worker.
//!
//! A decoder crate exports one [DecoderKind]: what it is ([About]) and how one is made from its parameters. A kind can
//! also be made while the app runs ([DecoderKind::made]), such as from a script. The host
//! feeds a [Decoder] the items of its input tracks in time order and writes what it puts into its [Output] onto its
//! output tracks. A decoder knows neither where it runs nor what a track is, so the same crate runs in the app, in a
//! worker process and as a sandboxed plugin.

#![no_std]

extern crate alloc;

mod decoder;
mod kind;

pub use decoder::{Decoded, Decoder, Input, NotAnItem, Output, Span, Taken};
pub use kind::{About, BadFile, BadParams, DecodeFile, DecoderKind, FileDecoder, ItemType, MakeDecoder, Params, Port, Shape, no_params};

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 1;

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_items as _;
