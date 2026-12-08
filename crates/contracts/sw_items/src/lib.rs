//! Item types on tracks that no ww_stdlib crate owns: power readings, USB Power Delivery messages, register
//! accesses, decoded fields.

#![no_std]

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 1;
