//! Logic analyzers: what one is asked for and what fits it, its data as levels, and a capture as digital lanes (LA-1).
//!
//! An analyzer serves `ww_logic_analyzer::LogicAnalyzer`, and `LogicStream` where it streams. This crate makes no call to a
//! device: it finds the items to call ([port]), checks what is asked ([check]), turns the answers into levels ([raw],
//! [Toggles]) and writes them ([TakeWriter]); [stream] does all of that for a stream (LA-2).
//! Levels are kept as a bank of digital signals, which holds where each channel changes; [check::LEVELS_MAX] says how many
//! levels a capture may have.

mod bank;
pub mod check;
mod describe;
mod fault;
pub mod port;
pub mod rate;
pub mod raw;
pub mod stream;
mod toggles;
pub mod trigger;
mod write;

pub use describe::MarkDescriber;
pub use fault::ChunkFault;
pub use toggles::Toggles;
pub use write::{Lane, TakeError, TakeWriter, lane_label};
