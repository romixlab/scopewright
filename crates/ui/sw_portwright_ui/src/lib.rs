//! Portwright's panels: power switches, the meter, plug state, USB Power Delivery offers.
//!
//! Each module is one panel, a widget kind of the app's layouts. [meter] is the one to copy from; `docs/wave.md`
//! walks through it.

mod board;
pub mod info;
pub mod inputs;
pub mod meter;
pub mod pd;
pub mod pins;
pub mod power;
pub mod settings;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api as _;
use sw_tree as _;
