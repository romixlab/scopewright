//! The register and bit-field editor over a register map.
//!
//! The [RegisterEditor] shows the registers of a chip with what was last read of them, and edits the ones the chip lets
//! a host write. It talks to no device: the panel around it takes a [RegisterRequest] at a time, sends it over its bus
//! and hands back the answer. No chip is chosen by itself: [chip_choice] lets the person pick one of the maps.

mod choice;
mod editor;
mod view;

pub use choice::chip_choice;
pub use editor::{Reach, RegisterEditor, RegisterRequest};

// The edges of the crate map; each `as _` goes once code names the crate.
use egui as _;
use sw_panels as _;
use sw_regmap as _;
use ve_device as _;
