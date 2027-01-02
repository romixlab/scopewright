//! The readers of sound files (FILE-23), behind the contract a module has: one of every format, and one of raw samples.
//!
//! `sw_sound_files` tells the formats and reads the bytes. This crate brings it the bytes the app gives, and says what a file
//! holds: one recording with one track, when it started, what the file says of itself, and what of it is damaged.

mod blocks;
mod found;
mod pour;
mod raw;
mod recognise;
mod rest;
mod sound;
mod start;

use eventfull_reader_module::Module;

pub use found::SOUND;
pub use raw::{RawNumber, RawOrder, RawSettings};

/// The id of the module where it stands alone, which its settings group starts with.
pub const MODULE: &str = "tech.vhrd.scopewright-readers.sound";
/// The id of the reader of sound files.
pub const FILES: &str = "sound";
/// The id of the reader of raw samples.
pub const RAW: &str = "sound-raw";

/// The readers of sound files alone. The id of their settings is the same as in the app.
pub fn module() -> Module {
    add(Module::new(MODULE, "Sound files", env!("CARGO_PKG_VERSION"), "MIT OR Apache-2.0"))
}

/// `module` with these readers and their settings. The id of `module` is [MODULE] or what stands before one of its dots.
pub fn add(module: Module) -> Module {
    module.reader(sound::Sound).reader(raw::Raw).group::<RawSettings>()
}
