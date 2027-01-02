//! `layouts.panel_lanes` and `layouts.set_panel_lane` (TL-379): the small lanes of the open panels.
//!
//! A panel holds a [PanelLaneLink] for each of its lanes and tells there what the lane shows. A command leaves the look it
//! wants with the link, and the panel takes that before its next frame and keeps it with the layout.
//!
//! A lane is of the project its window shows, also after the window went to another one. A command reaches the lanes of
//! its own project only.
//!
//! A lane draws live values, which are not recorded. Whether its moment can be shown on the timeline is looked up in the
//! runs of the project ([run_at]).

use crate::{LayoutHost, LayoutSession};
use core::num::NonZeroUsize;
use std::sync::{Arc, Mutex, Weak};
use sw_actors::{Connection, ProjectKey};
use sw_api_types::{RunId, TileNumber, TimeRange, TrackId};
use sw_capture::eventfull_store::{HoleWhy, Refused, Store, StoreError, TimelineTrack, describe};
use sw_capture::{Captures, Tick, TickSpan, Ticks};
use sw_layouts_api::{LayoutError, PANEL_LANE_SPAN_MAX, PANEL_LANES_MAX, PanelLaneLook, PanelLaneOwned, PanelLaneScale};
use sw_recording::RecordedSession as _;
use sw_session_api::ChangeKind;
use sw_session_host::calls::invalid;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// One item is read to learn whether a stretch holds any.
const ONE: NonZeroUsize = NonZeroUsize::new(1).expect("not zero");

/// What a small lane shows now, as its panel tells it.
pub type PanelLaneTold = PanelLaneOwned;

/// A small lane of an open panel as the commands reach it: the panel holds it for as long as it draws the lane.
#[derive(Default)]
pub struct PanelLaneLink {
    /// `None` until the lane was drawn.
    told: Mutex<Option<PanelLaneTold>>,
    wanted: Mutex<Option<PanelLaneLook>>,
    /// Draws the panel again, once it said how.
    wake: Mutex<Option<sw_looks::Wake>>,
}

impl core::fmt::Debug for PanelLaneLink {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PanelLaneLink")
            .field("told", &self.told)
            .field("wanted", &self.wanted)
            .finish_non_exhaustive()
    }
}

impl PanelLaneLink {
    /// Tells what the lane shows from now on.
    pub fn tell(&self, told: PanelLaneTold) {
        *locked(&self.told) = Some(told);
    }

    /// The look a command wanted last, once.
    pub fn take(&self) -> Option<PanelLaneLook> {
        locked(&self.wanted).take()
    }

    /// Runs `wake` when a command wants another look: a panel at rest draws no frame to take it in.
    pub fn on_wanted(&self, wake: sw_looks::Wake) {
        *locked(&self.wake) = Some(wake);
    }

    fn want(&self, look: PanelLaneLook) {
        *locked(&self.wanted) = Some(look);
        let wake = locked(&self.wake).clone();
        if let Some(wake) = wake {
            wake();
        }
    }

    fn is(&self, tile: TileNumber, name: &str) -> bool {
        locked(&self.told).as_ref().is_some_and(|told| told.tile == tile && told.name.as_str() == name)
    }
}

/// The small lanes of the open panels, in the order they opened.
#[derive(Default)]
pub struct PanelLanes {
    open: Vec<OpenLane>,
}

/// A lane of an open panel, and whose project it is of.
struct OpenLane {
    link: Weak<PanelLaneLink>,
    /// The connection of the panel's window.
    caller: Connection,
    /// The project of a panel that stays on one, whichever its window shows.
    project: Option<ProjectKey>,
}

impl PanelLanes {
    /// Makes a small lane known for as long as its panel holds the link: one of the window on `caller`, of `project` where the
    /// panel stays on one.
    pub fn open(&mut self, (caller, project): (Connection, Option<ProjectKey>)) -> Arc<PanelLaneLink> {
        let link = Arc::new(PanelLaneLink::default());
        self.open.retain(|lane| lane.link.strong_count() > 0);
        self.open.push(OpenLane { link: Arc::downgrade(&link), caller, project });
        link
    }
}

/// The run of the project in `session` whose value of `track` shows at `at` of its session's time, a running recording
/// included; `None` where none has one: before the first value, in a gap and between two recordings.
///
/// # Errors
///
/// When the project does not read.
pub fn run_at<S: LayoutSession>(session: &S, track: TrackId, at: Tick) -> Result<Option<RunId>, StoreError> {
    Shown::of(session, track)?.run_at(at)
}

/// Whether a value of `track` of the project in `session` stands or holds anywhere in `range` of its session's time.
///
/// # Errors
///
/// When the project does not read.
pub fn holds<S: LayoutSession>(session: &S, track: TrackId, range: TimeRange) -> Result<bool, StoreError> {
    Shown::of(session, track)?.holds(range)
}

/// The lanes of the project of `session`, in the order they opened.
fn open<H: LayoutHost>(process: &Arc<H>, session: &H::Session) -> Vec<Arc<PanelLaneLink>> {
    let lanes: Vec<_> = locked(process.panel_lanes())
        .open
        .iter()
        .filter_map(|lane| Some((lane.link.upgrade()?, lane.caller, lane.project)))
        .collect();
    let is_here = |caller, project| process.shown_on(caller, project).id() == session.id();
    lanes
        .into_iter()
        .filter(|(_, caller, project)| is_here(*caller, *project))
        .map(|(link, ..)| link)
        .collect()
}

/// What each drawn lane of the project the call of `cx` is for shows: by tile, those of a tile in the order they opened.
pub(crate) fn list<H: LayoutHost>(
    process: &Arc<H>,
    cx: &CallContext,
) -> Result<MaxLen<Vec<PanelLaneOwned>, PANEL_LANES_MAX>, CallError<LayoutError>> {
    let session = process.session_of(cx)?;
    let lanes = open(process, &session).into_iter();
    let mut told: Vec<_> = lanes.filter_map(|lane| locked(&lane.told).clone()).collect();
    // stable: the lanes of a tile keep their order
    told.sort_by_key(|lane| lane.tile);
    told.truncate(PANEL_LANES_MAX);
    Ok(MaxLen::new(told).expect("cut to PANEL_LANES_MAX"))
}

/// Wants `look` of the lane `name` of the panel in `tile`, one of the project the call of `cx` is for.
pub(crate) fn set<H: LayoutHost>(
    process: &Arc<H>,
    cx: &CallContext,
    (tile, name): (TileNumber, &str),
    look: PanelLaneLook,
) -> Result<(), CallError<LayoutError>> {
    if matches!(look.scale, PanelLaneScale::Unknown(_)) {
        return Err(invalid(2, "a scale of a later version"));
    }
    if look.span.get() == 0 {
        return Err(invalid(2, "a span of 0 ms shows nothing"));
    }
    if look.span > PANEL_LANE_SPAN_MAX {
        return Err(CallError::Api(LayoutError::PanelLaneSpan));
    }
    let session = process.session_of(cx)?;
    let lane = open(process, &session).into_iter().find(|lane| lane.is(tile, name));
    let lane = lane.ok_or(CallError::Api(LayoutError::UnknownPanelLane))?;
    lane.want(look);
    process.note(ChangeKind::Layout);
    Ok(())
}

/// A track as the timeline of a project shows it: its recordings, the later over the earlier.
struct Shown {
    store: Arc<Store>,
    lane: Arc<TimelineTrack>,
    /// From the track's clock to the session's.
    shift: Ticks,
    /// The session's time now, on the track's clock: a value holds no longer than to here.
    now: Tick,
}

impl Shown {
    fn of<S: LayoutSession>(session: &S, track: TrackId) -> Result<Self, StoreError> {
        let captures: Captures = session.tapes().captures().clone();
        let store = Arc::clone(captures.store());
        let lane = store.timeline()?.track(track)?;
        let shift = lane.clock.and_then(|clock| captures.placement().shift(clock)).unwrap_or(Ticks(0));
        let now = on_lane(Tick(session.clock().now().raw()), shift);
        Ok(Self { store, lane, shift, now })
    }

    /// The run that shows at `at` of session time and has a value then.
    fn run_at(&self, at: Tick) -> Result<Option<RunId>, StoreError> {
        let at = on_lane(at, self.shift);
        // nothing is known of the time to come but what is written there already
        let from = if at > self.now { at } else { Tick(i64::MIN) };
        // the last part is the one that holds `at`, from its start on: a gap ends the part before it
        let Some(part) = self.lane.coverage(through(from, at)).pop() else {
            return Ok(None);
        };
        let Some(owner) = part.owner else { return Ok(None) };
        let holes = self.lane.holes(Some(TickSpan::instant(at)));
        // late items may be missing in a backfill's hole, but those that are there hold
        if holes.iter().any(|hole| !matches!(hole.why, HoleWhy::Backfill(_))) {
            return Ok(None);
        }
        Ok(self.has_value(owner.run, part.span)?.then_some(owner.run))
    }

    /// Whether a value stands or holds anywhere in `range` of session time, its end included.
    fn holds(&self, range: TimeRange) -> Result<bool, StoreError> {
        let (start, end) = (Tick(range.start.raw()), Tick(range.end.raw()));
        if self.run_at(start)?.is_some() {
            return Ok(true);
        }
        let asked = through(on_lane(start, self.shift), on_lane(end, self.shift));
        for part in self.lane.coverage(asked) {
            if let Some(owner) = part.owner
                && self.has_value(owner.run, part.span)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether the track holds an item in `span`, which `run` shows over. Samples on a grid fill what their run shows
    /// over.
    fn has_value(&self, run: RunId, span: TickSpan) -> Result<bool, StoreError> {
        let described = self.store.described(run)?;
        if described.track_by_id(self.lane.id).is_some_and(describe::is_grid) {
            return Ok(true);
        }
        let mut items = match self.lane.cursor(Some(span)) {
            Ok(items) => items,
            Err(StoreError::Refused(Refused::WrongKind { .. })) => return Ok(true),
            Err(error) => return Err(error),
        };
        while let Some(batch) = items.next_batch(ONE)? {
            if !batch.items.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Session time `at` on a clock that `shift` places on the session's.
fn on_lane(at: Tick, shift: Ticks) -> Tick {
    Tick(at.0.saturating_sub(shift.0))
}

/// The ticks from `from` to `last`, which is among them.
fn through(from: Tick, last: Tick) -> TickSpan {
    TickSpan::new(from, Tick(last.0.saturating_add(1))).unwrap_or_else(|| TickSpan::instant(from))
}
