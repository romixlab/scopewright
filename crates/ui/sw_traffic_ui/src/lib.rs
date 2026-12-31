//! The Live traffic panel (NET-8): what of this PC's traffic can be captured, and a capture's start and stop.
//!
//! It is the widget kind [TRAFFIC]. It reads and starts through the commands of `traffic`, so an agent does the same.

mod model;
mod panel;
mod widget;

pub use widget::{TRAFFIC, TrafficWidget};
