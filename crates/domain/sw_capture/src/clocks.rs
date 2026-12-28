//! The clocks of a project's sessions (PLAT-19).
//!
//! Each session counts its own host clock from its start, under a key of its own ([SessionClock]), and anchors it to
//! UTC ([WALL_CLOCK]): every run carries the map, and the project holds it as a manual segment from the session's
//! open on. A project opened again places the runs of earlier sessions on the session's clock through those anchors
//! ([Placement]), so tapes of different days do not overlap.
//!
//! A project saved before has its runs on [HOST_CLOCK] and no anchor. Its anchor is estimated once from the file's
//! time, which is when its last run ended at the latest ([is_estimated]).

use crate::{CaptureError, Captures, HOST_CLOCK};
use eventfull_core::{CallOwned, ClockRef, PutMapSegment, RunId};
use eventfull_store::{ClockGraph, ClockNames, Store, StoreError};
use eventfull_time::{At, Clock, ClockError, ClockKey, ClockMap, ClockOrigin, MapSegment, Rate, Rounding, Tick, Ticks};
use std::collections::BTreeMap;
use std::sync::Arc;
use ww_si::Magnitude;
use ww_tape::Segment;

/// The key of UTC, the same for every producer: one tick a nanosecond from the Unix epoch.
pub const WALL_CLOCK: ClockKey = ClockKey(ww_tape::UNIX_CLOCK_KEY.get());

/// A session's host clock: a key of its own and where its tick 0 is in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionClock {
    key: ClockKey,
    wall_zero: Tick,
}

impl SessionClock {
    /// The clock of the session of `record`, whose tick 0 is `wall_zero` on UTC.
    pub fn new(record: [u8; 16], wall_zero: Tick) -> Self {
        let root = ww_tape::api_root_id(crate::PRODUCER);
        let key = ww_tape::clock_key(root, &[Segment::Name("session"), Segment::Key(&record)], 0).get();
        Self { key: ClockKey(key), wall_zero }
    }

    /// Its key, which the tracks and anchors of the session name.
    pub fn key(&self) -> ClockKey {
        self.key
    }

    /// Where its tick 0 is on UTC.
    pub fn wall_zero(&self) -> Tick {
        self.wall_zero
    }

    /// The clock as a run describes it: 1 GHz, from the session's start.
    pub(crate) fn clock(&self) -> Result<Clock, ClockError> {
        Clock::with_tick_resolution(self.key, ClockOrigin::Boot, nanoseconds(), "host".into())
    }

    /// The clock as a question names it: every session of a project calls its own "host", this one is "session".
    ///
    /// # Errors
    ///
    /// [ClockError] when the clock cannot be made.
    pub fn named(&self) -> Result<Clock, ClockError> {
        Clock::with_tick_resolution(self.key, ClockOrigin::Boot, nanoseconds(), "session".into())
    }

    /// Its map onto [WALL_CLOCK], from the Unix epoch on.
    pub(crate) fn anchor(&self) -> ClockMap {
        ClockMap::offset(self.key, WALL_CLOCK, Tick(self.wall_zero.0.saturating_neg()), Tick(0))
    }
}

/// UTC as a run describes it.
pub(crate) fn wall() -> Result<Clock, ClockError> {
    Clock::with_tick_resolution(WALL_CLOCK, ClockOrigin::UnixEpoch, nanoseconds(), "utc".into())
}

pub(crate) fn nanoseconds() -> Rate {
    Rate::new(Magnitude::pow10(9))
}

/// Whether the place of the tracks on `clock` is estimated: those of a project saved before sessions had clocks of
/// their own, anchored by the file's time.
pub fn is_estimated(clock: ClockKey) -> bool {
    clock == HOST_CLOCK
}

/// Where the clocks of a project's runs sit on the session's clock: the ticks to add to one of theirs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    shifts: BTreeMap<ClockKey, Ticks>,
    names: Arc<ClockNames>,
}

impl Placement {
    /// Whether it goes by `names`.
    pub(crate) fn is_named_by(&self, names: &Arc<ClockNames>) -> bool {
        Arc::ptr_eq(&self.names, names)
    }

    /// The same places by `names`, which know the runs begun since.
    pub(crate) fn renamed(&self, names: Arc<ClockNames>) -> Self {
        let shifts = self.shifts.iter().map(|(clock, shift)| (names.renamed(*clock, &self.names), *shift)).collect();
        Self { shifts, names }
    }

    /// [Self::shift] of the clock that `clock`, as a comment or a marker keeps it, means; `None` also for one of a
    /// recording that the project does not know.
    pub fn shift_of(&self, clock: ClockRef) -> Option<Ticks> {
        self.shift(self.names.resolve(clock)?)
    }

    /// The ticks to add to a tick of `clock` to place it on the session's clock; `None` for a clock with no route to
    /// it.
    pub fn shift(&self, clock: ClockKey) -> Option<Ticks> {
        self.shifts.get(&clock).copied()
    }

    /// Each clock placed, as a map onto `session`, the session's own: that one has none.
    pub fn maps(&self, session: ClockKey) -> Vec<ClockMap> {
        let others = self.shifts.iter().filter(|(clock, _)| **clock != session);
        others.map(|(clock, shift)| ClockMap::offset(*clock, session, Tick(0), Tick(shift.0))).collect()
    }
}

/// Where a run sits on the session's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunPlace {
    /// The clock its tracks count.
    pub clock: ClockKey,
    /// The ticks to add to a tick of it to place it on the session's clock.
    pub shift: Ticks,
}

impl RunPlace {
    /// Where a run of the session itself sits on `clock`, the session's: where it counts.
    pub fn own(clock: ClockKey) -> Self {
        Self { clock, shift: Ticks(0) }
    }

    /// Whether the place is estimated ([is_estimated]).
    pub fn is_estimated(&self) -> bool {
        is_estimated(self.clock)
    }
}

/// Anchors `session` in `store` and, for a project saved before, its runs on [HOST_CLOCK] by `file_time`. Returns
/// where every clock of the project sits on the session's.
///
/// # Errors
///
/// [CaptureError::Store] when the graph cannot be read or an anchor cannot be put.
pub(crate) fn place(store: &Store, session: SessionClock, file_time: Option<Tick>) -> Result<Placement, CaptureError> {
    let graph = store.clock_graph()?;
    if graph.current(session.key, WALL_CLOCK).is_none() {
        put_anchor(store, &session.anchor())?;
    }
    let unplaced = !graph.has_path(HOST_CLOCK, WALL_CLOCK);
    if let (true, Some(file_time)) = (unplaced, file_time)
        && let Some(end) = host_end(store)?
    {
        let estimated = SessionClock {
            key: HOST_CLOCK,
            wall_zero: Tick(file_time.0.saturating_sub(end.0)),
        };
        put_anchor(store, &estimated.anchor())?;
    }
    Ok(placement(&store.clock_graph()?, session.key))
}

/// [place] for a store opened to read, which takes no anchor: each clock placed through its route to [WALL_CLOCK],
/// [HOST_CLOCK] without one by the file's last change, as [place] estimates it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn place_read(store: &Store, session: SessionClock, file_time: Option<Tick>) -> Result<Placement, CaptureError> {
    let graph = store.clock_graph()?;
    let on_session = |wall: Tick| Ticks(wall.0.saturating_sub(session.wall_zero.0));
    let mut shifts = BTreeMap::from([(session.key, Ticks(0))]);
    for clock in graph.clocks().filter(|clock| *clock != WALL_CLOCK) {
        if let Ok(on) = graph.convert(At::new(clock, Tick(0)), WALL_CLOCK, Rounding::NearestEven) {
            shifts.insert(clock, on_session(on.mapped.at.tick));
        }
    }
    if let (false, Some(file_time)) = (graph.has_path(HOST_CLOCK, WALL_CLOCK), file_time)
        && let Some(end) = host_end(store)?
    {
        shifts.insert(HOST_CLOCK, on_session(Tick(file_time.0.saturating_sub(end.0))));
    }
    Ok(Placement { shifts, names: Arc::clone(graph.names()) })
}

/// Puts the one segment of `map` as the project's own.
pub(crate) fn put_anchor(store: &Store, map: &ClockMap) -> Result<(), StoreError> {
    let segment: MapSegment = *map.segments().first().expect("an offset map has one segment");
    // the store writes the clocks with their runs
    store.call(CallOwned::PutMapSegment(PutMapSegment {
        from: map.from(),
        to: map.to(),
        segment,
        one_way: false,
        from_run: None,
        to_run: None,
    }))?;
    Ok(())
}

/// The latest tick any run reaches on [HOST_CLOCK]: 0 for runs that reach none; `None` when no run has a track on it.
fn host_end(store: &Store) -> Result<Option<Tick>, StoreError> {
    let runs: Vec<RunId> = store.project().state().runs.keys().copied().collect();
    let mut end = None;
    for run in runs {
        if !store.described(run)?.clocks.values().any(|clock| clock.key() == HOST_CLOCK) {
            continue;
        }
        let reached = store.read_run(run)?.ends()?.get(&HOST_CLOCK).copied().unwrap_or(Tick(0));
        end = Some(end.map_or(reached, |end: Tick| end.max(reached)));
    }
    Ok(end)
}

/// Where each clock of `graph` sits on `session`'s clock.
pub(crate) fn placement(graph: &ClockGraph, session: ClockKey) -> Placement {
    let mut shifts = BTreeMap::from([(session, Ticks(0))]);
    for clock in graph.clocks().filter(|clock| *clock != WALL_CLOCK) {
        if let Ok(on) = graph.convert(At::new(clock, Tick(0)), session, Rounding::NearestEven) {
            shifts.insert(clock, Ticks(on.mapped.at.tick.0));
        }
    }
    Placement { shifts, names: Arc::clone(graph.names()) }
}

impl Captures {
    /// Tick `tick` of clock `clock` in session time of this store, through its clock graph; `None` without a path.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the graph cannot be read.
    pub fn on_session(&self, (clock, tick): (ClockKey, Tick)) -> Result<Option<Tick>, CaptureError> {
        let graph = self.store.clock_graph()?;
        let on = graph.convert(At::new(clock, tick), self.session.key(), Rounding::NearestEven);
        Ok(on.ok().map(|on| on.mapped.at.tick))
    }
}
