//! Decoders attached to tracks, their parameters, and decoded items as tables.

mod lanes;
mod lines;
mod model;
pub mod panel;
mod params;
mod rate;
mod view;

pub use panel::{DECODERS_INFO, DecodersWidget};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api as _;
use sw_capture as _;
use sw_decode as _;
use ve_device as _;
