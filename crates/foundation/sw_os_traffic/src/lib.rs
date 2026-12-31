//! Live traffic of this PC, taken from the system itself (NET-8).
//!
//! [`sources`] lists what the system has: its network cards and its USB buses, each with its state and, where it can't be
//! captured, the reason. It needs no rights and opens none of them.
//!
//! A capture needs rights the app never has. The program `scopewright-capture` opens it, and a [`Request`] is all it can be
//! asked for: [`Request::to_args`] writes its arguments, [`Request::from_args`] checks them on the other side. [`Refused`] says
//! in one number why it did not start. [`way`] says how the program gets its rights on this PC, if it is there at all.
//!
//! [`filter`] turns the text of a capture filter into the program the kernel runs. [`Ask`] is what a
//! person agrees to have opened, and [`Options`] what a module may ask of a capture beside it.

/// The id of the part of the app that opens the sources for a module.
pub const OPENER: &str = "tech.vhrd.scopewright.traffic";

mod ask;
mod filter;
mod helper;
mod link;
mod options;
mod refused;
mod request;
mod sources;

pub use ask::{Ask, AskError};
pub use filter::{FILTER_TEXT_MAX, FilterError, filter};
#[cfg(target_os = "linux")]
pub use helper::way_in;
pub use helper::{HELPER, HELPER_FOLDER, HELPER_GROUP, POLICY, Way, way};
pub use link::Link;
pub use options::Options;
pub use refused::Refused;
pub use request::{BUFFER_MAX, CardName, FilterStep, Reach, Request, RequestError, SNAP_MAX, SOURCES_MAX, STEPS_MAX, Source, Times};
#[cfg(target_os = "linux")]
pub use sources::sources_in;
pub use sources::{Found, State, link_of, sources, why_none};
