//! Charts of a signal's timing: edge timing, eye and bathtub, from the samples of a lane or from its items.
//!
//! A lane of samples is read as numbers and its edges are found in them; of a lane of items each start is an edge;
//! of a bank of signals each change of the signal that the channel names.

mod draw;
mod eye;
mod signal;
mod source;
mod wire;

pub(crate) use draw::{draw, stretch};
pub use signal::SAMPLES_MAX;
pub(crate) use signal::{Held, Signal};
pub(crate) use source::{Lanes, lacks};
