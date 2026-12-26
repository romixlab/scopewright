//! Charts of a signal's timing: edge timing, eye and bathtub, from the samples of a lane or from its items.
//!
//! A lane of samples is read as numbers and its edges are found in them; of a lane of items each start is an edge.

mod draw;
mod eye;
mod settings;
mod signal;
mod source;

pub(crate) use draw::{draw, stretch};
pub use settings::{EDGES_TAKEN, EdgesTaken, EyeMask, Hexagon, QUANTITIES, TimingSettings};
pub(crate) use settings::{name_of, named};
pub use signal::SAMPLES_MAX;
pub(crate) use signal::{Held, Signal};
pub(crate) use source::{Lanes, lacks};
