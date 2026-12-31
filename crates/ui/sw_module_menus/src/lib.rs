//! The entries of modules as the menus of the app show them (DATA-25): on a lane, a selection, a table and a device, and in
//! the menu of modules.
//!
//! Each stands under the name of its module, with the id of the module beside it: a label is the module's own word and may look
//! like one of the app. A choice starts nothing here. It tells what was chosen, and the app goes the way that its own menu
//! goes. An entry that calls its module (DATA-26) goes to [ModuleCalls] of the window, which asks where the gate asks.

mod asked;
mod calls;
mod lanes;
mod menu_bar;
mod rows;
mod words;

pub use asked::{ask_call, take_calls, tell_call};
pub use calls::{CALL_IT, CALL_TITLE, CallSaid, DONT_CALL, ModuleCalls};
pub use lanes::{LaneNames, lane_call, lane_export, offered_on_lane, offered_on_selection, span_call, span_export};
pub use menu_bar::{chosen_in_menu_bar, in_menu_bar};
pub use rows::{Row, rows_ui};
#[cfg(feature = "test-support")]
pub use sw_module_entries::made;
pub use sw_module_entries::{Entry, Runs};
pub use words::{label, title};
