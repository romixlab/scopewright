//! I2C buses: read, write and write-read transactions, saved command lists, transactions on a track.
//!
//! A saved transaction (`sw_library_api::I2cTransaction`) is sent as the [call](fn@call) of `ww_i2c::I2c` that does it, and
//! the answer tells the bytes read. The [text] forms are what a person types and reads. The [Shelf] keeps a list per
//! bus in a folder; a [BusFile](bench::BusFile) is what a project keeps of a bus. A [BusRequest](control::BusRequest) is
//! any call of a bus, also those that turn it on or scan it. A call the session sees on a device is known by its [bus_call] and turned into the item of the
//! bus's I2C track by [transcribe] (I2C-2), and told as text by [CallDescriber] (AI-20).

mod address;
pub mod bench;
mod bus;
pub mod call;
pub mod control;
mod describe;
mod maps;
mod names;
mod saved;
pub mod sent;
#[cfg(not(target_arch = "wasm32"))]
mod shelf;
pub mod text;
pub mod watch;

pub use address::ChipAddress;
pub use bus::{Answered, BusCall, bus_call, method_path, named_path, transcribe};
pub use call::{I2C_CRATE, I2C_TRAIT, Method, READ_MAX, Reply, WireError, answer, call, reply};
pub use describe::{CALL_DONE, CALL_FAILED, CALL_NACK, CallDescriber};
pub use maps::{chip_map, map_check};
pub use names::{BadBus, Bus, PATH_MAX, ROLE_MAX};
pub use saved::SavedError;
#[cfg(not(target_arch = "wasm32"))]
pub use shelf::{Shelf, ShelfError};
