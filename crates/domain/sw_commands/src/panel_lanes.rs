//! `layouts.panel_lanes`, `layouts.set_panel_lane` and `view.show_target` (TL-379): the small lanes of the open panels.
//!
//! A panel holds a [PanelLaneLink] for each of its lanes and tells there what the lane shows. A command leaves the look it
//! wants with the link, and the panel takes that before its next frame and keeps it with the layout.
//!
//! A lane is of the project its window shows, also after the window went to another one. A command reaches the lanes of
//! its own project only.
//!
//! A lane draws live values, which are not recorded. Whether its moment can be shown on the timeline is looked up in the
//! runs of the project ([Commands::recorded_at]).

use crate::Commands;
use crate::process::Process;
use crate::state::Session;
use core::num::NonZeroUsize;
use std::sync::{Arc, Mutex, Weak};
use sw_actors::{Connection, ProjectKey};
use sw_api_types::{LookupError, RunId, SourceRefOwned, TargetOwned, TileNumber, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::{HoleWhy, Refused, Store, StoreError, TimelineTrack, describe};
use sw_capture::{Captures, Tick, TickSpan, Ticks};
use sw_layouts_api::{LayoutError, PANEL_LANE_SPAN_MAX, PANEL_LANES_MAX, PanelLaneLook, PanelLaneOwned, PanelLaneScale};
use sw_links::LinkHost as _;
use sw_session::{Mover, View};
use sw_session_api::ChangeKind;
use sw_session_host::calls::invalid;
use sw_session_host::lock::locked;
use sw_view_api::ViewError;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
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
pub(crate) struct PanelLanes {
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

impl Commands {
    /// Makes a small lane known to the commands for as long as its panel holds the link. The lane is of the project this
    /// handle shows, now and later.
    pub fn panel_lane(&self) -> Arc<PanelLaneLink> {
        let mut lanes = locked(&self.process.panel_lanes);
        let link = Arc::new(PanelLaneLink::default());
        lanes.open.retain(|lane| lane.link.strong_count() > 0);
        lanes.open.push(OpenLane {
            link: Arc::downgrade(&link),
            caller: self.caller,
            project: self.project,
        });
        link
    }

    /// Where the project this handle reads has `track` recorded at `at` of its session's time, a running recording
    /// included; `None` where it has not: before the first value, in a gap, between two recordings, and where the project
    /// does not read. A value holds until the next one.
    pub fn recorded_at(&self, track: TrackId, at: Tick) -> Option<TrackRef> {
        let session = self.shown();
        let run = Shown::of(&session, track).and_then(|shown| shown.run_at(at)).ok().flatten()?;
        // the runs of a compared project are none of this one
        let is_own = session.tapes().run(run).is_some();
        is_own.then_some(TrackRef { run, track })
    }
}

/// The lanes of the project of `session`, in the order they opened.
fn open(process: &Arc<Process>, session: &Session) -> Vec<Arc<PanelLaneLink>> {
    let lanes: Vec<_> = locked(&process.panel_lanes)
        .open
        .iter()
        .filter_map(|lane| Some((lane.link.upgrade()?, lane.caller, lane.project)))
        .collect();
    let is_here = |caller, project| {
        let panel = Commands { process: Arc::clone(process), caller, project };
        panel.shown().id == session.id
    };
    lanes
        .into_iter()
        .filter(|(_, caller, project)| is_here(*caller, *project))
        .map(|(link, ..)| link)
        .collect()
}

/// What each drawn lane of the project the call of `cx` is for shows: by tile, those of a tile in the order they opened.
pub(crate) fn list(
    process: &Arc<Process>,
    cx: &CallContext,
) -> Result<MaxLen<Vec<PanelLaneOwned>, PANEL_LANES_MAX>, CallError<LayoutError>> {
    let session = process.session(cx)?;
    let lanes = open(process, &session).into_iter();
    let mut told: Vec<_> = lanes.filter_map(|lane| locked(&lane.told).clone()).collect();
    // stable: the lanes of a tile keep their order
    told.sort_by_key(|lane| lane.tile);
    told.truncate(PANEL_LANES_MAX);
    Ok(MaxLen::new(told).expect("cut to PANEL_LANES_MAX"))
}

/// Wants `look` of the lane `name` of the panel in `tile`, one of the project the call of `cx` is for.
pub(crate) fn set(
    process: &Arc<Process>,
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
    let session = process.session(cx)?;
    let lane = open(process, &session).into_iter().find(|lane| lane.is(tile, name));
    let lane = lane.ok_or(CallError::Api(LayoutError::UnknownPanelLane))?;
    lane.want(look);
    process.note(ChangeKind::Layout);
    Ok(())
}

/// Selects and shows `target` of the caller's session, as `by`, as a click on a link to it does.
///
/// # Errors
///
/// [ViewError::NotRecorded] for a moment or a stretch of a track of the project that holds nothing then.
pub(crate) fn show_target(process: &Process, cx: &CallContext, by: Mover, target: &TargetOwned) -> Result<(), CallError<ViewError>> {
    let session = process.session(cx)?;
    if let TargetOwned::Source(source) = target {
        return show_source(process, cx, (&session, by), source);
    }
    if let TargetOwned::Range(range) | TargetOwned::Stretch { range, .. } = target
        && range.end < range.start
    {
        return Err(invalid(0, "the range ends before it starts"));
    }
    if let TargetOwned::Stretch { track, range } = target
        && is_known(&session, *track)
    {
        let holds = Shown::of(&session, track.track).and_then(|shown| shown.holds(*range));
        if !holds.map_err(|error| Error::internal(error.to_string()))? {
            return Err(CallError::Api(ViewError::NotRecorded));
        }
    }
    sw_links::show_target(process, session.id, by, target)
}

/// Opens the view of the device of `source`, or brings the open one to the front, as `by`.
fn show_source(
    process: &Process,
    cx: &CallContext,
    (session, by): (&Session, Mover),
    source: &SourceRefOwned,
) -> Result<(), CallError<ViewError>> {
    if !process.knows_role(source.role.0.as_str()) {
        return Err(CallError::Api(ViewError::Lookup { lookup: LookupError::UnknownSource }));
    }
    // It moves what the person sees: the same leave as a selection, which stays as it is.
    let may = |view: &mut View| view.select(by, view.get().selection.clone());
    session.change_view(may).map_err(CallError::Api)?;
    process.open_device(cx, source.role.clone())
}

/// Whether `track` is one of a run on the tapes of `session`. The look-up of the target says what another one lacks, and
/// finds those of a compared project.
fn is_known(session: &Session, track: TrackRef) -> bool {
    let tapes = session.tapes();
    let store = Arc::clone(tapes.captures().store());
    let is_own = tapes.run(track.run).is_some();
    drop(tapes);
    is_own && store.described(track.run).is_ok_and(|run| run.track_by_id(track.track).is_some())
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
    fn of(session: &Session, track: TrackId) -> Result<Self, StoreError> {
        let captures: Captures = session.tapes().captures().clone();
        let store = Arc::clone(captures.store());
        let lane = store.timeline()?.track(track)?;
        let shift = lane.clock.and_then(|clock| captures.placement().shift(clock)).unwrap_or(Ticks(0));
        let now = on_lane(Tick(session.clock.now().raw()), shift);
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
