//! The device log view: lines with level and source, filters, jump to the timeline.

mod file;
mod lines;
pub mod panel;
pub mod pick;
mod shelf;
pub mod sources;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api as _;
use ve_device as _;
use ve_theme as _;
