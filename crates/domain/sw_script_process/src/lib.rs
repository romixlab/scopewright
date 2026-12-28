//! A process per run of a script (SCR-1): a script that takes all memory, overflows its stack or crashes the language
//! ends its own process and nothing else.
//!
//! [Processes] is the app's side, a [Language](sw_script::Language) that runs each script in a process of its own.
//! [serve] is the side of that process, around the language that does the work. Between them go the messages of
//! [sw_link::script]. The app checks each one: a script is untrusted, and so is what its process says.
//!
//! The web has no processes, so there the crate is empty.
#![cfg(not(target_arch = "wasm32"))]

mod analysis;
mod child;
pub mod convert;
mod decoder;
mod flags;
mod line;
mod look;
mod processes;
mod program;
mod remote;
mod serve;
mod words;

pub use processes::Processes;
pub use serve::{Leash, SCRIPT_ARG, ServeError, serve};
pub use sw_link::WORKER_FILE as WORKER;
