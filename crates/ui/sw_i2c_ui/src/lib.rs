//! The I2C commander: transactions to send, saved per device, with the register editor.
//!
//! The [CommanderPanel] holds the rows of one bus: each a read, a write or a write-read of a chip, sent through the
//! session's commands as a call of `ww_i2c::I2c`, and saved as the bus's list in the library. The [I2cWidget] puts it
//! in a tab, opened from the device view as the dedicated view of an I2C bus.

mod panel;
mod request;
mod rows;
mod table;
mod widget;

pub use panel::CommanderPanel;
pub use widget::{I2C_COMMANDER, I2cWidget};

// spirit-level: allow(stop-gap-comments) I2C-3 is a FEATURES.md id; spl takes an id's area for letters only
// TODO(I2C-3): edit a chip's registers by its register map once sw_regmap models them.
use sw_regmap_ui as _;
