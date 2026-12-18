//! I2C buses: read, write and write-read transactions, saved command lists, transactions on a track.
//!
//! A saved transaction (`sw_library_api::I2cTransaction`) is sent as the [call](fn@call) of `ww_i2c::I2c` that does it, and
//! the answer tells the bytes read. The [text] forms are what a person types and reads. The [Shelf] keeps a list per
//! bus in a folder. A call the session sees on a device is known by its [bus_call] and turned into the item of the
//! bus's I2C track by [transcribe] (I2C-2), and told as text by [CallDescriber] (AI-20).

mod bus;
pub mod call;
mod describe;
#[cfg(not(target_arch = "wasm32"))]
mod shelf;
pub mod text;

pub use bus::{Answered, BusCall, bus_call, method_path, transcribe};
pub use call::{I2C_CRATE, I2C_TRAIT, Method, READ_MAX, Reply, WireError, answer, call, reply};
pub use describe::{CALL_DONE, CALL_FAILED, CALL_NACK, CallDescriber};
#[cfg(not(target_arch = "wasm32"))]
pub use shelf::{Bus, PATH_MAX, ROLE_MAX, Shelf, ShelfError};
