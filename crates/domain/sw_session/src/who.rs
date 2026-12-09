//! The Who track: one span per act on hardware, on a track of the tape's run per actor, the lane of that actor.

use std::collections::BTreeMap;
use sw_api_types::{ActViewOwned, ActorId, ActorKind, TimeRange, TrackId};
use sw_capture::eventfull_store::{ChunkCache, EventsWriter, RunSnapshot};
use sw_capture::{Capture, EventsTrack, Tick, TrackHints};
use sw_items::ITEMS_CRATE;
use sw_items::act::{ACT_PATH, ACTOR_DIMENSION, WHO_LABEL};
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};

/// Most actors with a lane on one tape's Who track; an act of one more is not written.
pub const WHO_LANES_MAX: usize = 64;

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
    /// The tape has a lane for [WHO_LANES_MAX] actors.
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
    writer: EventsWriter,
}

/// The acts of one tape, a lane per actor.
#[derive(Default)]
pub struct WhoTrack {
    lanes: BTreeMap<ActorId, Lane>,
    /// Acts written on every lane.
    acts: u64,
}

impl core::fmt::Debug for WhoTrack {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WhoTrack").field("lanes", &self.lanes.len()).field("acts", &self.acts).finish()
    }
}

/// The tick of session time `at` on the host clock: one a nanosecond.
fn tick(at: sw_api_types::SessionTime) -> Tick {
    Tick(at.raw())
}

impl WhoTrack {
    /// Writes `act` of `doer` as a span on its lane of `capture`, adding the lane at the actor's first act. Returns
    /// whether the lane is new, so the caller names the actor in the store.
    ///
    /// # Errors
    ///
    /// [WhoError] when the lane cannot be added or the item cannot be written.
    pub fn push(&mut self, capture: &mut Capture, act: &ActViewOwned, doer: Doer<'_>) -> Result<bool, WhoError> {
        let payload = act.to_ww_bytes_owned().map_err(WhoError::Encode)?;
        let added = !self.lanes.contains_key(&act.actor);
        if added {
            if self.lanes.len() >= WHO_LANES_MAX {
                return Err(WhoError::TooManyLanes { max: WHO_LANES_MAX });
            }
            let shape = EventsTrack {
                label: WHO_LABEL,
                dimensions: &[(ACTOR_DIMENSION, doer.name)],
                item_crate: ITEMS_CRATE,
                item_path: ACT_PATH,
                spans: true,
            };
            let (track, writer) = capture.add_events(&shape, TrackHints::default()).map_err(WhoError::Capture)?;
            self.lanes.insert(act.actor, Lane { track, writer });
        }
        let lane = self.lanes.get_mut(&act.actor).expect("the lane was added above");
        let (start, end) = (tick(act.span.start), tick(act.span.end));
        lane.writer.push(start, end.max(start), 0, &payload).map_err(|e| WhoError::Capture(e.into()))?;
        self.acts += 1;
        Ok(added)
    }

    /// The acts in `run` that overlap `range`, of `actor` when given, read through `cache`, in order of start.
    pub fn acts(&self, run: &RunSnapshot, cache: &ChunkCache, range: TimeRange, actor: Option<ActorId>) -> Vec<ActViewOwned> {
        let span = sw_capture::TickSpan::new(tick(range.start), Tick(tick(range.end).0.saturating_add(1)));
        let mut acts = Vec::new();
        let lanes = self.lanes.iter().filter(|(id, _)| actor.is_none_or(|actor| **id == actor));
        for (_, lane) in lanes {
            // late items went to the backfill run, under the same track
            let runs = core::iter::once(run).chain(run.backfill.as_deref());
            for track in runs.filter_map(|run| run.tracks.get(&lane.track)) {
                // a chunk that fails its check ends the read; the acts before it are still shown
                let Ok(read) = track.items(span, cache) else { continue };
                let decoded = read.items.iter().filter_map(|item| ActViewOwned::from_ww_bytes_owned(&item.payload).ok());
                acts.extend(decoded.filter(|act| act.span.start < range.end && range.start <= act.span.end));
            }
        }
        acts.sort_by_key(|act| act.span.start);
        acts
    }

    /// The track of `actor`'s lane, once it acted.
    pub fn lane(&self, actor: ActorId) -> Option<TrackId> {
        self.lanes.get(&actor).map(|lane| lane.track)
    }

    /// How many acts the track holds.
    pub fn len(&self) -> u64 {
        self.acts
    }

    /// Whether the track holds no act.
    pub fn is_empty(&self) -> bool {
        self.acts == 0
    }
}
