//! The `data` area of the command API: the entries, tables, files, imports, steps, recipes, settings and places of a
//! project, and which of its calls ask the person.
//!
//! [calls] are the calls of modules from the app's menus. [DataArea] serves the area over a [DataHost], the app that serves it. Every call comes through the gate of that app, which
//! asks [asks::ruled] how a call on data is ruled and shows the person what [shown::Shown] tells.

mod area;
pub mod asks;
pub mod calls;
mod datasets;
pub mod derive;
mod desk;
mod edited;
mod entries;
mod files;
mod filled;
#[cfg(not(target_arch = "wasm32"))]
mod goes;
mod host;
pub mod import;
mod in_use;
#[cfg(not(target_arch = "wasm32"))]
mod jobs;
#[cfg(not(target_arch = "wasm32"))]
mod kept_on_pc;
mod leaves;
mod marks;
pub mod places;
pub mod recipes;
mod ruling;
mod running;
pub mod settings;
pub mod shown;
pub mod steps;
pub mod tables;
mod tried;

pub use area::DataArea;
pub use desk::Desk;
#[cfg(not(target_arch = "wasm32"))]
pub use desk::{Drives, Opener};
pub use files::write_entry;
pub use filled::Filled;
#[cfg(not(target_arch = "wasm32"))]
pub use filled::end_all;
pub use host::{DataHost, DataSession};
pub use sw_step_tries::all_importers;
