//! Item types on tracks that no ww_stdlib crate owns: power readings, USB Power Delivery messages, register
//! accesses, decoded fields, acts on the Who track.

#![no_std]

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api_types as _;

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 1;
