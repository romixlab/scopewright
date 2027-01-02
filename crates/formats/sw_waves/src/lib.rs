//! The waveforms of simulations and logic analyzers (FILE-38, FILE-40): VCD, FST and GHW files read into a bank of their
//! signals.
//!
//! - [vcd], [ghw] and [fst] each read a format, first its definitions and then its changes.
//! - [Levels] is the value of a signal, each bit with one of nine levels.
//! - [keep] is where the changes go: banks of signals, and items on tracks.
//! - [add] puts the readers into a module of file readers.
//!
//! A file is untrusted: every length is checked before its use and every count has a limit named `_MAX`. A damaged or cut
//! file is read as far as it goes, and whatever is not read is told with the reason.

mod bytes;
mod counts;
mod describe;
pub mod fst;
pub mod ghw;
mod import;
pub mod keep;
mod levels;
mod names;
mod scopes;
mod signals;
mod time;
pub mod vcd;

pub use describe::{LevelsDescriber, TextDescriber};
pub use import::{FST, GHW, SCOPES_FIELD, SCOPES_GROUP, VCD, WaveSettings, WaveSettingsOwned, add};
pub use levels::{Level, Levels};

/// The extensions of VCD files, in lower case.
pub const VCD_EXTENSIONS: &[&str] = &["vcd"];
/// The extensions of FST files, in lower case.
pub const FST_EXTENSIONS: &[&str] = &["fst"];
/// The extensions of GHW files, in lower case.
pub const GHW_EXTENSIONS: &[&str] = &["ghw"];
