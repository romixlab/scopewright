//! Capture commands: record, stop, and bounded reads of tracks: summaries, items over a range, measurements.

#![no_std]

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 1;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_items as _;
