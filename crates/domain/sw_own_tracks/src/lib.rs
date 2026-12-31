//! The values of a program outside the app, on tracks of its own on the timeline (SCR-3).
//!
//! [OwnTracks] takes numbers, quantities, texts and blocks of samples by name from any thread. A thread of its own
//! connects to the running app with [sw_client], makes a track for each name and fills it.
//!
//! ```no_run
//! # fn example() -> Result<(), Box<dyn std::error::Error>> {
//! use sw_client::Options;
//! use sw_own_tracks::{Mode, OwnTracks, Value};
//! use ww_si::Millis;
//!
//! let bench = OwnTracks::open(&Options::new("supply test"), Mode::Live)?;
//! bench.log("setpoint", Value::Number(3.3), None)?;
//! bench.log("state", Value::Text("ramping".to_owned()), None)?;
//! bench.close(Millis::new(2_000));
//! # Ok(())
//! # }
//! ```
//!
//! - [Mode::Live] never waits: what the app cannot take is dropped, counted, and told on the track.
//! - [Mode::Record] waits up to a limit and then fails: a test that records misses nothing in silence.
//! - Nothing waits without a limit, the end of the program included ([OwnTracks::close]).

#![cfg(not(target_arch = "wasm32"))]

mod clock;
mod error;
mod link;
mod own;
mod queue;
mod series;
mod state;
mod unit;
mod value;
mod work;

pub use error::{LogError, OpenError};
pub use own::{Mode, OwnTracks};
pub use queue::QUEUE_MAX;
pub use state::{LINES, NAMES_MAX};
pub use unit::Unit;
pub use value::{Samples, Value};
