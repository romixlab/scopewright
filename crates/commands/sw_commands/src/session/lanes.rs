//! `session.lanes`: the order and size of the lanes of the timeline, and which of them show and are pinned (TL-389).

use super::Reply;
use crate::process::Process;
use crate::state::Session;
use crate::{compare, project};
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::{LookupError, TrackId};
use sw_lane_split::{Arranged, Form, LaneEdit, LaneNow, PlaceAt, Points};
use sw_session_api::{
    ArrangedKind, ArrangedLaneOwned, LANE_SIZE_MAX, LANE_SIZE_MIN, LANES_ARRANGED_MAX, LaneArrangementOwned, LanePlace, LanePoints,
    SessionError, ViewLayoutOwned,
};
use sw_session_host::calls::{cut, invalid};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// Why the lanes of the signals of a bank stay where they are.
const SIGNALS: &str = "each signal of this recording has a lane of its own, which no command arranges";
/// Why a table has no lane to arrange.
const ROWS: &str = "the track counts rows, not time: it has no lane";

/// The `lanes` level of `session`, as [Commands](crate::Commands) serves it.
pub struct LanesLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> LanesLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// Makes `edit` in the layout of the session of the caller of `cx`, and tells it to the timelines that are open.
    fn edit(&self, cx: &CallContext, edit: LaneEdit) -> Reply<()> {
        let session = self.process.session(cx)?;
        let bytes = with_lanes(&session, |lanes, kept| {
            for track in edit.tracks() {
                has_lane(lanes, track)?;
            }
            lanes.edited(kept, &edit).map_err(|e| project::io("written", &e))
        })?;
        let bytes = MaxLen::new(bytes).map_err(|e| project::io("written", &e))?;
        compare::set_layout(&session, &ViewLayoutOwned { bytes })?;
        self.process.lanes.arranged.tell(session.id, edit);
        // wakes the windows, whose timelines make the edit in their next frame
        self.process.looks.moved();
        Ok(())
    }
}

/// What `read` makes of the lanes of `session` and the bytes of the layout its project keeps.
fn with_lanes<T>(session: &Session, read: impl FnOnce(&Arranged<'_>, Option<&[u8]>) -> Reply<T>) -> Reply<T> {
    let captures = session.tapes().captures().clone();
    let kept = session.tapes().view_layout();
    let tracks = captures.lanes().map_err(|e| project::io("read", &e))?;
    read(&Arranged::of(captures.store(), &tracks, captures.clock().key()), kept.as_deref())
}

/// Refuses a `track` whose lane cannot be arranged.
fn has_lane(lanes: &Arranged<'_>, track: TrackId) -> Reply<()> {
    match lanes.form(track) {
        Some(Form::Lane | Form::Bank) => Ok(()),
        Some(Form::Signals) => Err(invalid(0, SIGNALS)),
        Some(Form::Rows) => Err(invalid(0, ROWS)),
        None => Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTrack })),
    }
}

/// How `lane` reads.
fn told(lane: LaneNow) -> ArrangedLaneOwned {
    ArrangedLaneOwned {
        track: lane.track,
        name: MaxLen::new(cut(&lane.name, sw_session_api::LANE_NAME_MAX).to_owned()).expect("cut to its most"),
        kind: match lane.form {
            Form::Lane | Form::Rows => ArrangedKind::Track,
            Form::Bank => ArrangedKind::Logic,
            Form::Signals => ArrangedKind::Signals,
        },
        size: lane.size.map(|Points(size)| LanePoints(size)),
        shows: lane.shows,
        pinned: lane.pinned,
    }
}

/// The lanes of `tracks` put to `at`; refused where that is no order.
fn placed(tracks: Vec<TrackId>, at: LanePlace) -> Reply<LaneEdit> {
    if tracks.is_empty() {
        return Err(invalid(0, "no lane is named"));
    }
    let mut seen = BTreeSet::new();
    if !tracks.iter().all(|track| seen.insert(*track)) {
        return Err(invalid(0, "a lane is named twice"));
    }
    let (at, beside) = match at {
        LanePlace::First => (PlaceAt::First, None),
        LanePlace::Last => (PlaceAt::Last, None),
        LanePlace::Before { track } => (PlaceAt::Before(track), Some(track)),
        LanePlace::After { track } => (PlaceAt::After(track), Some(track)),
        LanePlace::Unknown(_) => return Err(invalid(1, "the place is one of a newer version")),
    };
    if beside.is_some_and(|track| seen.contains(&track)) {
        return Err(invalid(1, "a lane does not go next to itself"));
    }
    Ok(LaneEdit::Place { tracks, at })
}

impl sw_session_api::lanes::Lanes for LanesLevel<'_> {
    async fn list(&self, cx: &CallContext) -> Reply<LaneArrangementOwned> {
        let session = self.process.session(cx)?;
        let mut all = with_lanes(&session, |lanes, kept| Ok(lanes.now(&sw_lane_split::saved_layout(kept))))?;
        let left_out = all.len().saturating_sub(LANES_ARRANGED_MAX);
        all.truncate(LANES_ARRANGED_MAX);
        Ok(LaneArrangementOwned {
            lanes: MaxLen::new(all.into_iter().map(told).collect()).expect("cut to its most"),
            left_out: Count::new(u32::try_from(left_out).unwrap_or(u32::MAX)),
        })
    }

    async fn place(&self, cx: &CallContext, tracks: MaxLen<Vec<TrackId>, LANES_ARRANGED_MAX>, at: LanePlace) -> Reply<()> {
        self.edit(cx, placed(tracks.into_inner(), at)?)
    }

    async fn size(&self, cx: &CallContext, track: TrackId, size: Option<LanePoints>) -> Reply<()> {
        if size.is_some_and(|size| !(LANE_SIZE_MIN..=LANE_SIZE_MAX).contains(&size)) {
            return Err(invalid(1, "a lane is from 16 to 4096 points"));
        }
        let size = size.map(|LanePoints(size)| Points(size));
        self.edit(cx, LaneEdit::Size { track, size })
    }

    async fn show(&self, cx: &CallContext, track: TrackId, shows: bool) -> Reply<()> {
        self.edit(cx, LaneEdit::Show { track, shows })
    }

    async fn pin(&self, cx: &CallContext, track: TrackId, pinned: bool) -> Reply<()> {
        self.edit(cx, LaneEdit::Pin { track, pinned })
    }
}
