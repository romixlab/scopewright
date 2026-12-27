//! The register and bit-field editor over a register map.
//!
//! The [RegisterEditor] shows the registers of any [ChipMap](sw_regmap::ChipMap) with what was last read of them, and
//! edits the ones the chip lets a host write. It talks to no device: the panel around it takes a [RegisterRequest] at
//! a time, sends it over its bus and hands back the answer.
//!
//! No register is picked by itself, and nothing is asked of the chip before a click.

mod cells;
mod detail;
mod editor;
mod steps;
mod view;
mod words;

pub use editor::{Reach, RegisterEditor, RegisterRequest};

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_panels as _;
