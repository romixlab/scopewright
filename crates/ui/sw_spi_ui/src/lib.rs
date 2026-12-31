//! The panel of an SPI bus: its transfers, and one to send (SPI-4).
//!
//! The [SpiPanel] shows the newest transfers of the bus's lane, whoever made them, sends bytes typed in hex, and starts and
//! stops a watch of the bus. It never changes how the bus runs as a side effect: only its button "Set up the bus" does.
//!
//! The [SpiWidget] puts the panel in a tab, opened from the device view as the dedicated view of an SPI bus.

mod calls;
mod lane;
mod line;
mod list;
mod named;
mod panel;
mod setup;
mod watch;
mod widget;

pub use panel::SpiPanel;
pub use widget::{SPI_BUS, SpiWidget};
