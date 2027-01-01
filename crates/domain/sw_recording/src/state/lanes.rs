//! The lanes that the recording of a source goes on on once its device is back (REC-19).

use sw_api_types::{SessionId, TrackId};
use ww_si::Nanos;

/// Where the recording of a source goes on once its device is back.
#[derive(Clone)]
pub struct Lanes {
    pub(crate) session: SessionId,
    pub(crate) tracks: Vec<TrackId>,
    /// When the wait began, in UTC.
    pub(crate) since: Nanos<i64>,
}
