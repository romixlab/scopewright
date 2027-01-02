//! The clip of a span (SCR-1): what of a session's tracks goes in, and its copy onto a run of its own.
//!
//! [plan] takes the tracks a call names as they are now, [copy] writes them onto a run its caller begins. A run whose call
//! is gone, or that failed, is dropped with its [Unjoined].

mod clip;
mod room;
mod write;

pub use clip::{Copied, Plan, Unjoined, copy, plan};
