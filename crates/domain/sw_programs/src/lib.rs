//! The module programs of this PC for every contract (DATA-14).
//!
//! [Listed] is a module in use, the app's own or an allowed program. [InUse] has those of steps and readers.

mod in_use;
mod listed;

// The programs of steps and readers start with it.
#[cfg(not(target_arch = "wasm32"))]
use eventfull_table_client as _;

pub use in_use::{InUse, ReaderModule, StepModule};
pub use listed::{Listed, StartError};
