//! Portwright's panels: power switches, the meter, plug state, USB Power Delivery offers, and the farm of many dongles.
//!
//! Each module is one panel, a widget kind of the app's layouts. [meter] is the one to copy from; `docs/wave.md`
//! walks through it.

mod board;
pub mod farm;
pub mod info;
pub mod inputs;
pub mod meter;
pub mod pd;
pub mod pins;
pub mod power;
pub mod settings;
