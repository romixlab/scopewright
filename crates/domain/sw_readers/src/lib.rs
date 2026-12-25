//! The readers of files that come with the app (DATA-15), behind the contract a module has: the app runs its own and those
//! of a module alike.

mod csv;
mod labspec;

use eventfull_reader_module::Module;

/// The id of the module, which its settings groups start with.
pub const MODULE: &str = "tech.vhrd.scopewright-readers";

/// The app's own readers.
pub use labspec::{LabspecSettings, TextCodePage};

pub fn built_in() -> Module {
    labspec::add(csv::add(empty(MODULE, "Files")))
}

/// The reader of LabSpec files alone, for a program of its own. Its settings group has the same id as in the app.
pub fn labspec_alone() -> Module {
    labspec::add(empty(MODULE, "LabSpec files"))
}

fn empty(id: &str, label: &str) -> Module {
    Module::new(id, label, env!("CARGO_PKG_VERSION"), "MIT OR Apache-2.0")
}
