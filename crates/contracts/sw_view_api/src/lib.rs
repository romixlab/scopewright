//! The shared view: selection, cursors, visible range and markers, the same for a person and an agent.

#![no_std]

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 1;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_items as _;
