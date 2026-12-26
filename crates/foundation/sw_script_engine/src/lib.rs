//! The engine a script runs in (SCR-1): Rhai with limits, and nothing of the app.
//!
//! A script is an untrusted text. [engine] makes the one kind of engine there is: it keeps the [Limits] it is given and
//! has no files, no network, no `eval`, no import, no clock and no `sleep`. What a script reaches beyond that, the
//! caller registers. [Meter] counts its steps and ends it, [compile] makes bytecode of its text, and [fault] says what
//! ended it.
//!
//! The limits end a script that computes, calls or nests without end. They do not bound the memory all its values take
//! together: a caller that runs a text nobody vouches for does so in a process that the system holds to a limit.

mod engine;
mod fault;
mod limits;
mod meter;
mod nested;
mod sizes;
mod work;

pub use engine::{Failed, compile, end, engine, fail, limit_values, read};
pub use fault::{Fault, FaultKind, Place, fault, place};
pub use limits::{Limits, Steps};
pub use meter::{Look, Meter, STEPS_PER_LOOK};
pub use nested::{NESTED_MAX, is_shallow};
/// The language, with the features the engine is built with: a caller names no version of its own.
pub use rhai;
pub use sizes::HeldBytes;
/// The counts of [Limits] and [Steps], for a caller that has no such types of its own.
pub use ww_si;
