//! The lanes of the recordings that wait for their device (REC-19): the timeline shows a light of its own on them.
//!
//! Which lanes they are is worked out once, as the wait begins: a stream records on a track of the running recording, a
//! sound card on those of its last take.

use crate::Commands;
use crate::state::Session;
use std::sync::{Arc, Weak};
use sw_api_types::{SourceRefOwned, TrackId};
use sw_session_host::recorders::source_ref;
use ww_si::Nanos;

/// Where the recording of a source goes on once its device is back.
#[derive(Clone)]
pub(crate) struct Lanes {
    session: Weak<Session>,
    tracks: Vec<TrackId>,
    /// When the wait began, in UTC.
    since: Nanos<i64>,
}

/// A lane whose recording waits for its device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingLane {
    /// The lane's track.
    pub track: TrackId,
    /// The role of the device it waits for.
    pub device: String,
    /// When the wait began, in UTC.
    pub since: Nanos<i64>,
}

impl Lanes {
    /// Those of `tracks`, whose recording in `session` waits from now on.
    pub(crate) fn from_now(session: &Arc<Session>, tracks: Vec<TrackId>) -> Self {
        let now = session.clock.wall_zero().0.saturating_add(session.clock.now().raw());
        Self { session: Arc::downgrade(session), tracks, since: Nanos::new(now) }
    }

    /// The track the running recording of `session` writes `source`, a device's stream, on.
    pub(crate) fn of_stream(session: &Arc<Session>, source: &SourceRefOwned) -> Self {
        let tracks = {
            let tapes = session.tapes();
            let run = tapes.recording().and_then(|(at, _)| tapes.run(at.run));
            let devices = run.map(|(_, run)| run.devices()).unwrap_or_default().iter();
            let same = devices.filter(|device| source_ref(&device.source.role, &device.source.stream) == *source);
            same.map(|device| device.id).collect()
        };
        Self::from_now(session, tracks)
    }
}

impl Commands {
    /// The lanes of the session shown whose recording waits for its device.
    pub fn waiting_lanes(&self) -> Vec<WaitingLane> {
        let waits = self.process.inputs.away();
        if waits.is_empty() {
            return Vec::new();
        }
        let session = self.shown();
        let mut lanes = Vec::new();
        for away in waits {
            let Some(on) = away.lanes.filter(|lanes| lanes.session.ptr_eq(&Arc::downgrade(&session))) else {
                continue;
            };
            let device = away.info.source.role.0.to_string();
            lanes.extend(on.tracks.into_iter().map(|track| WaitingLane { track, device: device.clone(), since: on.since }));
        }
        lanes
    }
}
