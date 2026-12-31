//! The entries that modules put into the app's menus (DATA-25), read from what each says of itself in its shape file: no module
//! runs for it.
//!
//! [entries] is the one list. The command `data.module_entries` answers it page by page ([page]), and the menus of the app
//! show it, so an agent and a person see the same entries with the same reasons. A module's words are cleaned and cut before
//! anyone reads them. [clicked] is what a module that an entry calls is told of what was clicked (DATA-26).

pub mod clicked;
mod entries;
mod fits;
#[cfg(any(test, feature = "test-support"))]
pub mod made;
mod works;

pub use entries::{Entry, Runs, entries, page};
pub use fits::Columns;
