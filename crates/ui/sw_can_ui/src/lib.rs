//! CAN panels: the frame table, send and periodic messages.
//!
//! The [CanPanel] shows one bus of a device: its state, its frames as they come or a row per identifier (CAN-5), frames to
//! send once or on a timer and those the project keeps (CAN-7), and the signals of a DBC file (CAN-6). It asks the session's
//! commands, so what it does passes the gate as an agent's would. The [CanWidget] puts it in a tab, opened from the device
//! view as the dedicated view of `ww_can_bus::Can`.

mod draft;
mod frames;
mod panel;
mod receiving;
mod request;
mod saved;
mod sections;
mod send;
mod signals;
mod status;
mod timers;
mod widget;

pub use frames::Shown;
pub use panel::CanPanel;
pub use sections::Sections;
pub use signals::{Picked, Picker, use_picker};
pub use widget::{CAN_BUS, CanWidget};
