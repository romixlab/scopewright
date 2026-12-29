//! Starts a program of ours over its standard input and output, limits its memory, confines it and ends it.
//!
//! The host calls [start]; the program calls [confine], then [Confined::limit_memory]. Neither side knows here what the
//! program is for or what is said over the streams.
//!
//! [Running] is for a host that waits for its program; [Program] is one whose end is told, with its streams
//! [on a runtime](on_runtime).

mod confine;
#[cfg(not(target_arch = "wasm32"))]
mod end;
#[cfg(not(target_arch = "wasm32"))]
mod group;
#[cfg(unix)]
mod inherited;
mod open;
#[cfg(not(target_arch = "wasm32"))]
mod program;
#[cfg(not(target_arch = "wasm32"))]
mod running;
#[cfg(not(target_arch = "wasm32"))]
mod streams;

pub use confine::{ConfineError, Confined, MemoryHeld, confine};
#[cfg(not(target_arch = "wasm32"))]
pub use end::{Death, End};
pub use open::{OpenPart, stays_open};
#[cfg(not(target_arch = "wasm32"))]
pub use program::Program;
#[cfg(not(target_arch = "wasm32"))]
pub use running::{Input, Output, Running, start};
#[cfg(not(target_arch = "wasm32"))]
pub use streams::{AsyncInput, AsyncOutput, on_runtime};
