//! The GPIO pin table: mode, level, pull and speed per pin, read and set.

pub mod panel;

mod levels;
mod request;
mod rows;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api as _;
use sw_tree as _;
