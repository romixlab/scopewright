//! I2C buses: read, write and write-read transactions, saved command lists, transactions on a track.
//!
//! The [text] forms of addresses and bytes are what a person types and reads. The [Shelf] keeps the list of saved
//! transactions (`sw_library_api::I2cTransaction`) of each bus in a folder.

#[cfg(not(target_arch = "wasm32"))]
mod shelf;
pub mod text;

#[cfg(not(target_arch = "wasm32"))]
pub use shelf::{Bus, PATH_MAX, ROLE_MAX, Shelf, ShelfError};
