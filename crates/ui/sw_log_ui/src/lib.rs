//! The device log view: lines with level and source, filters, jump to the timeline.

mod lines;
pub mod panel;
pub mod pick;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api as _;
use sw_tree as _;
use ve_device as _;
use ve_theme as _;
