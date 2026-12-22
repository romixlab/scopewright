//! GPIO banks: mode, level, pull and speed per pin, edges on a track.

pub mod bank;
pub mod edges;

// The edges of the crate map; each `as _` goes once code names the crate.
use ww_si as _;
