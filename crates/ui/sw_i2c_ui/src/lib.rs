//! The tile of an I2C bus: its power and wires, the chips on it with their registers, and single transactions.
//!
//! The [BusTile] is made of pieces, each in a file of its own, that share one [TileBus]: it turns the bus on, scans it
//! and sends to it, one request at a time, and says where it stands as one [BusState] (I2C-4). A chip with a register
//! map shows the editor of `sw_regmap_ui` (I2C-3), one without a grid of bytes that a person names (I2C-5). A register
//! read on a timer shows as a chart (I2C-6). Everything sent goes through the session's commands, as an agent's would.
//!
//! The [I2cWidget] puts the tile in a tab, opened from the device view as the dedicated view of an I2C bus.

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
mod named;
mod naming;
mod on_pc;
mod pick;
mod power;
mod saved;
mod sent;
mod state;
mod tile;
mod widget;
mod wires;

pub use bus::{Answered, NotNow, REQUESTS_MAX, Ticket, TileBus};
pub use calls::Refusal;
pub use state::{BusPins, BusState, Refused};
pub use tile::BusTile;
pub use widget::{I2C_COMMANDER, I2cWidget};
