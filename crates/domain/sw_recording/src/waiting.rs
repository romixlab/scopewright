//! The lanes of the recordings that wait for their device (REC-19): the timeline shows a light of its own on them.
//!
//! Which lanes they are is worked out once, as the wait begins: a stream records on a track of the running recording, a
//! sound card on those of its last take.

use crate::host::RecordedSession;
pub use crate::state::lanes::Lanes;
use crate::state::waits::Away;
use sw_api_types::{SessionId, SourceRefOwned, TrackId};
use sw_session_api::InputStuckOwned;
use sw_session_host::recorders::source_ref;
use ww_si::Nanos;

/// A lane whose recording waits for its device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingLane {
    /// The lane's track.
    pub track: TrackId,
    /// The role of the device it waits for.
    pub device: String,
    /// When the wait began, in UTC.
    pub since: Nanos<i64>,
    /// The source it records.
    pub source: SourceRefOwned,
    /// Why it did not go on though its device came back (TL-4).
    pub stuck: Option<InputStuckOwned>,
}

impl Lanes {
    /// Those of `tracks`, whose recording in `session` waits from now on.
    pub(crate) fn from_now<S: RecordedSession>(session: &S, tracks: Vec<TrackId>) -> Self {
        let now = session.clock().wall_zero().0.saturating_add(session.clock().now().raw());
        Self { session: session.id(), tracks, since: Nanos::new(now) }
    }

    /// The track the running recording of `session` writes `source`, a device's stream, on.
    pub(crate) fn of_stream<S: RecordedSession>(session: &S, source: &SourceRefOwned) -> Self {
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

/// The lanes of `session` whose recording waits for its device, of all the recordings `away`.
pub fn lanes_of(session: SessionId, away: Vec<Away>) -> Vec<WaitingLane> {
    let mut lanes = Vec::new();
    for away in away {
        let Some(on) = away.lanes.filter(|lanes| lanes.session == session) else {
            continue;
        };
        let (source, stuck) = (away.info.source, away.stuck);
        lanes.extend(on.tracks.into_iter().map(|track| WaitingLane {
            track,
            device: source.role.0.to_string(),
            since: on.since,
            source: source.clone(),
            stuck: stuck.clone(),
        }));
    }
    lanes
}
