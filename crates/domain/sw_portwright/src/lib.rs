//! Portwright's own functions: power switches and power cycle, the meter, plug, SBU and hub state, button and
//! switch events, USB Power Delivery offers.
//!
//! Each module holds what one panel shows, as a [Model](sw_tree::live::Model). [words] puts the dongle's typed
//! refusals into plain text.

pub mod meter;
pub mod words;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_describe as _;
