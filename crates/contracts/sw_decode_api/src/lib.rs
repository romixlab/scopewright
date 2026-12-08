//! The decoder contract: the tracks a decoder reads and writes, its parameters, and the messages between a decoder
//! host and a worker.

#![no_std]

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 1;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_items as _;
