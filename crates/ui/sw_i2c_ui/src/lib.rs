//! The I2C commander: transactions to send, saved per device, with the register editor.
//!
//! The [CommanderPanel] holds the rows of one bus: each a read, a write or a write-read of a chip, sent through the
//! session's commands as a call of `ww_i2c::I2c`, and saved as the bus's list in the library. The [I2cWidget] puts it
//! in a tab, opened from the device view as the dedicated view of an I2C bus. Beside the rows it has a register view:
//! the editor of `sw_regmap_ui`, its reads and writes sent as the same calls (I2C-3).

mod panel;
mod registers;
mod request;
mod rows;
mod table;
mod widget;

pub use panel::CommanderPanel;
pub use widget::{I2C_COMMANDER, I2cWidget};

// The edge of the crate map for the register editor (I2C-3); the `as _` goes once code names the crate.
use sw_regmap_ui as _;
