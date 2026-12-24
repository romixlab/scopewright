//! Starts a program of ours over its standard input and output, limits its memory, confines it and ends it.
//!
//! The host calls [start]; the program calls [confine], then [Confined::limit_memory]. Neither side knows here what the
//! program is for or what is said over the streams.

mod confine;
#[cfg(not(target_arch = "wasm32"))]
mod end;
#[cfg(not(target_arch = "wasm32"))]
mod group;
#[cfg(unix)]
mod inherited;
mod open;
#[cfg(not(target_arch = "wasm32"))]
mod running;
#[cfg(any(target_os = "macos", all(test, unix)))]
mod watch;

pub use confine::{ConfineError, Confined, MemoryHeld, confine};
#[cfg(not(target_arch = "wasm32"))]
pub use end::{Death, End};
pub use open::{OpenPart, stays_open};
#[cfg(not(target_arch = "wasm32"))]
pub use running::{Running, start};
