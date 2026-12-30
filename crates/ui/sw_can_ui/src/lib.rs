//! CAN panels: the frame table, send and periodic messages.
//!
//! The [CanPanel] shows one bus of a device: its frames as they come or a row per identifier (CAN-5), and a frame to send
//! (CAN-7). It asks the session's commands, so what it does passes the gate as an agent's would. The [CanWidget] puts it in
//! a tab, opened from the device view as the dedicated view of `ww_can_bus::Can`.

mod draft;
mod frames;
mod panel;
mod receiving;
mod request;
mod send;
mod widget;

pub use frames::Shown;
pub use panel::CanPanel;
pub use widget::{CAN_BUS, CanWidget};
