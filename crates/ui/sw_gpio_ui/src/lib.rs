//! The GPIO pin table: mode, level, pull and speed per pin, read and set.

pub mod panel;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api as _;
use sw_tree as _;
use ve_device as _;
use ww_gpio as _;
