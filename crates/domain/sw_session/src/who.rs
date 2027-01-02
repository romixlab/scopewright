//! The Who track: one span per act on hardware, on a track of the tape's run per actor, the lane of that actor.
//!
//! The command API's [ActViewOwned] is on the design line `w0`; a tape stores the act as `sw_items::act::Act`, on a
//! stable wire line. The two convert here, the one place that knows both.

use std::collections::{BTreeMap, BTreeSet};
use sw_api_types::{ActViewOwned, ActorId, ActorKind, ApprovalId, Authority, GrantId, OutcomeOwned, RoleOwned};
use sw_api_types::{Effects, SessionTime, TimeRange, TrackId};
use sw_capture::eventfull_store::{EventItem, EventsWriter, RunReader, StoreError};
use sw_capture::{Capture, ClockPlace, EventsTrack, Tick, TickSpan, TrackHints};
use sw_items::act::{self as stored, ACT_PATH, ACTOR_DIMENSION, ActOwned, WHO_LABEL};
use sw_items::{ITEMS_VERSION, WIRE};
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use ww_si::Nanos;

/// Most actors with a lane on one tape's Who track; an act of one more is not written.
pub(crate) const WHO_LANES_MAX: usize = 64;

/// Who did an act: the actor's name and kind, as its lane and the store name it.
#[derive(Clone, Copy, Debug)]
pub struct Doer<'a> {
    /// The actor's name, the dimension of its lane.
    pub name: &'a str,
    /// Person, agent or tool.
    pub kind: ActorKind,
}

/// An act could not be written on the Who track.
#[derive(Debug)]
pub enum WhoError {
    /// The tape has a lane for `max` actors, the most it may.
    TooManyLanes {
        /// The most lanes allowed.
        max: usize,
    },
    /// The act does not encode as an item.
    Encode(ww_api::shrink_wrap::Error),
    /// The store refused the lane or the item.
    Capture(sw_capture::CaptureError),
}

impl core::fmt::Display for WhoError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            WhoError::TooManyLanes { max } => write!(f, "the Who track has a lane for {max} actors, the most it may"),
            WhoError::Encode(_) => f.write_str("the act does not encode as an item"),
            WhoError::Capture(_) => f.write_str("the store refused the act"),
        }
    }
}

impl core::error::Error for WhoError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            WhoError::TooManyLanes { .. } | WhoError::Encode(_) => None,
            WhoError::Capture(e) => Some(e),
        }
    }
}

/// One actor's lane: its track on the run and the writer of that track.
struct Lane {
    track: TrackId,
    /// The actor's name.
    name: String,
    writer: EventsWriter,
}

/// The acts of one tape, a lane per actor.
#[derive(Default)]
pub struct WhoTrack {
    /// Every lane's track, those written before this session's too.
    tracks: BTreeSet<TrackId>,
    /// The lanes this session writes, by actor; none once the tape's run is closed.
    lanes: BTreeMap<ActorId, Lane>,
    /// Acts this session wrote on every lane.
    acts: u64,
}

impl core::fmt::Debug for WhoTrack {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WhoTrack").field("tracks", &self.tracks.len()).field("acts", &self.acts).finish()
    }
}

/// The tick of session time `at` on the host clock: one a nanosecond.
fn tick(at: sw_api_types::SessionTime) -> Tick {
    Tick(at.raw())
}

impl WhoTrack {
    /// The Who track of a run written before, its lanes found by their label; `None` when the run has no lane.
    pub(crate) fn of_run(run: &RunReader) -> Option<Self> {
        let tracks: BTreeSet<TrackId> = run
            .events
            .tracks()
            .filter(|(_, def)| def.is_some_and(|def| def.label == WHO_LABEL))
            .map(|(track, _)| track)
            .collect();
        (!tracks.is_empty()).then(|| Self { tracks, ..Self::default() })
    }

    /// Lets go of the lanes' writers, so that the run can close; the lanes stay to be read.
    pub(crate) fn close(&mut self) {
        self.lanes.clear();
    }

    /// Seals each lane's open chunk, so that its acts are in the store's files while the run goes on.
    ///
    /// # Errors
    ///
    /// [StoreError] when a chunk cannot be written; the lanes before it are sealed.
    pub(crate) fn seal(&mut self) -> Result<(), StoreError> {
        self.lanes.values_mut().try_for_each(|lane| lane.writer.seal())
    }

    /// Writes `act` of `doer` as a span on its lane of `capture`, adding the lane at the actor's first act. Returns
    /// whether the lane is new, so the caller names the actor in the store.
    ///
    /// # Errors
    ///
    /// [WhoError] when the lane cannot be added or the item cannot be written.
    pub(crate) fn push(&mut self, capture: &mut Capture, act: &ActViewOwned, doer: Doer<'_>) -> Result<bool, WhoError> {
        let payload = stored_act(act).to_ww_bytes_owned().map_err(WhoError::Encode)?;
        let added = !self.lanes.contains_key(&act.actor);
        if added {
            if self.lanes.len() >= WHO_LANES_MAX {
                return Err(WhoError::TooManyLanes { max: WHO_LANES_MAX });
            }
            let shape = EventsTrack {
                label: WHO_LABEL,
                dimensions: &[(ACTOR_DIMENSION, doer.name)],
                item_crate: ITEMS_VERSION,
                item_path: ACT_PATH,
                item_wire: WIRE,
                spans: true,
            };
            let (track, writer) = capture.add_events(&shape, TrackHints::default()).map_err(WhoError::Capture)?;
            self.tracks.insert(track);
            self.lanes.insert(act.actor, Lane { track, name: doer.name.to_owned(), writer });
        }
        let lane = self.lanes.get_mut(&act.actor).expect("the lane was added above");
        let (start, end) = (tick(act.span.start), tick(act.span.end));
        lane.writer.push(start, end.max(start), 0, &payload).map_err(|e| WhoError::Capture(e.into()))?;
        self.acts += 1;
        Ok(added)
    }

    /// The acts that overlap `range` of the session's clock, of `actor` when given, in order of start; the run's clock
    /// sits at `place` on the session's. `read` gives the items of a lane's track over a span of the run's ticks (all
    /// of it for `None`): those that read, as a damaged chunk ends a read and the acts before it still show.
    pub(crate) fn acts(
        &self,
        read: &dyn Fn(TrackId, Option<TickSpan>) -> Vec<EventItem>,
        (range, place): (TimeRange, ClockPlace),
        actor: Option<ActorId>,
    ) -> Vec<ActViewOwned> {
        let (start, end) = (place.search_floor(tick(range.start)), place.search_ceil(tick(range.end)));
        let span = TickSpan::new(start, Tick(end.0.saturating_add(1)));
        let mut acts = Vec::new();
        for track in &self.tracks {
            // an item that does not decode is left out, as one of a later revision with a new variant
            let decoded = read(*track, span).into_iter().filter_map(|item| ActOwned::from_ww_bytes_owned(&item.payload).ok());
            let decoded = decoded
                .filter(|act| actor.is_none_or(|actor| act.actor == actor))
                .filter_map(|act| view_act(act, place));
            acts.extend(decoded.filter(|act| act.span.start < range.end && range.start <= act.span.end));
        }
        acts.sort_by_key(|act| act.span.start);
        acts
    }

    /// The track of `actor`'s lane, once it acted.
    pub fn lane(&self, actor: ActorId) -> Option<TrackId> {
        self.lanes.get(&actor).map(|lane| lane.track)
    }

    /// The track of every lane this session writes, with its actor's name.
    pub fn lanes(&self) -> impl Iterator<Item = (TrackId, &str)> {
        self.lanes.values().map(|lane| (lane.track, lane.name.as_str()))
    }

    /// How many acts this session wrote on the track.
    pub fn len(&self) -> u64 {
        self.acts
    }

    /// Whether this session wrote no act on the track.
    pub fn is_empty(&self) -> bool {
        self.acts == 0
    }
}

/// `act` as a tape stores it.
fn stored_act(act: &ActViewOwned) -> ActOwned {
    ActOwned {
        start: Nanos::new(act.span.start.raw()),
        end: Nanos::new(act.span.end.raw()),
        actor: act.actor,
        approver: act.approver,
        via: match act.via {
            Authority::Policy => stored::Authority::Policy,
            Authority::Grant(GrantId(n)) => stored::Authority::Grant(stored::GrantNumber(n)),
            Authority::Approval(ApprovalId(n)) => stored::Authority::Approval(stored::ApprovalNumber(n)),
            Authority::Unknown(at) => stored::Authority::Unknown(at),
        },
        role: act.role.as_ref().map(|role| role.0.clone()),
        path: act.path.clone(),
        args: act.args.clone(),
        effects: stored::Effects(act.effects.0),
        outcome: match &act.outcome {
            OutcomeOwned::Ok => stored::OutcomeOwned::Ok,
            OutcomeOwned::Failed { error } => stored::OutcomeOwned::Failed { error: error.clone() },
            OutcomeOwned::Denied => stored::OutcomeOwned::Denied,
            OutcomeOwned::Cancelled => stored::OutcomeOwned::Cancelled,
            OutcomeOwned::TimedOut => stored::OutcomeOwned::TimedOut,
            OutcomeOwned::Unknown(at) => stored::OutcomeOwned::Unknown(*at),
        },
    }
}

/// The act a tape stored, as the command API shows it on the session's clock, the run's at `place` on it; None when its
/// span ends before it starts.
fn view_act(act: ActOwned, place: ClockPlace) -> Option<ActViewOwned> {
    let on_session = |at: Nanos<i64>| SessionTime::new(Nanos::new(place.to_session(Tick(at.get())).0));
    let span = TimeRange::new(on_session(act.start), on_session(act.end)).ok()?;
    Some(ActViewOwned {
        span,
        actor: act.actor,
        approver: act.approver,
        via: match act.via {
            stored::Authority::Policy => Authority::Policy,
            stored::Authority::Grant(stored::GrantNumber(n)) => Authority::Grant(GrantId(n)),
            stored::Authority::Approval(stored::ApprovalNumber(n)) => Authority::Approval(ApprovalId(n)),
            stored::Authority::Unknown(at) => Authority::Unknown(at),
        },
        role: act.role.map(RoleOwned),
        path: act.path,
        args: act.args,
        effects: Effects(act.effects.0),
        outcome: match act.outcome {
            stored::OutcomeOwned::Ok => OutcomeOwned::Ok,
            stored::OutcomeOwned::Failed { error } => OutcomeOwned::Failed { error },
            stored::OutcomeOwned::Denied => OutcomeOwned::Denied,
            stored::OutcomeOwned::Cancelled => OutcomeOwned::Cancelled,
            stored::OutcomeOwned::TimedOut => OutcomeOwned::TimedOut,
            stored::OutcomeOwned::Unknown(at) => OutcomeOwned::Unknown(at),
        },
    })
}
