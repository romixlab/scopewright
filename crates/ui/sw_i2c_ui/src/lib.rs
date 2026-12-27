//! The I2C commander: transactions to send, saved per device, with the register editor.
//!
//! The [CommanderPanel] holds the rows of one bus: each a read, a write or a write-read of a chip, sent through the
//! session's commands as a call of `ww_i2c::I2c`, and saved as the bus's list in the library. The [I2cWidget] puts it
//! in a tab, opened from the device view as the dedicated view of an I2C bus. Beside the rows it has a register view:
//! the editor of `sw_regmap_ui`, its reads and writes sent as the same calls (I2C-3).
//!
//! The [BusTile] is the frame of the tile that takes the commander's place piece by piece (I2C-4): its [TileBus] turns
//! the bus on, scans it and sends to it, and says where it stands as one [BusState].

mod bus;
mod calls;
mod chart;
mod chips;
mod draft;
mod editor;
mod grid;
mod lane;
mod last;
mod line;
mod naming;
mod on_pc;
mod panel;
mod pick;
mod power;
mod registers;
mod request;
mod rows;
mod saved;
mod sent;
mod state;
mod table;
mod tile;
mod widget;
mod wires;

pub use bus::{Answered, NotNow, REQUESTS_MAX, Ticket, TileBus};
pub use calls::Refusal;
pub use panel::CommanderPanel;
pub use state::{BusPins, BusState, Refused};
pub use tile::BusTile;
pub use widget::{I2C_COMMANDER, I2cWidget};
