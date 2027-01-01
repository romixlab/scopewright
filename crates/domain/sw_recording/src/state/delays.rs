//! The delays of the sources that the sessions record, as last looked at (REC-26).

use std::sync::{Arc, Mutex};
use sw_delay::Delays;

/// The delays of the sources the sessions record, as last looked at. A clone is the same.
#[derive(Clone, Default)]
pub(crate) struct DelayTracks(pub(crate) Arc<Mutex<Vec<Delays>>>);
