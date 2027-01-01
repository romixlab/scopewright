//! The `layouts` area of the command API: saved layouts, widgets, tiles, XY views and panel lanes.
//!
//! [LayoutsArea] serves the area over a [LayoutHost], the app that serves it. Every call comes through the gate of that app,
//! which asks [tiling::asks] whether a call on tiles is put to the person.

mod belonging;
mod host;
pub mod layouts;
pub mod panel_lanes;
pub mod places;
pub mod text;
pub mod tiling;
pub mod tour;
pub mod xy;

pub use host::{LayoutHost, LayoutSession};
pub use layouts::LayoutsArea;
