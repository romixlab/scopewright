//! The clocks of a project's sessions (PLAT-19).
//!
//! Each session counts its own host clock from its start, under a key of its own ([SessionClock]), and anchors it to
//! UTC ([WALL_CLOCK]): every run carries the map, and the project holds it as a manual segment from the session's
//! open on. A project opened again places the runs of earlier sessions on the session's clock through those anchors
//! ([Placement]), so tapes of different days do not overlap. A tick goes onto the session's clock and back through the
//! place of its clock alone ([ClockPlace]).
//!
//! A project saved before has its runs on [HOST_CLOCK] and no anchor. Its anchor is estimated once from the file's
//! time, which is when its last run ended at the latest ([is_estimated]).

mod clock_place;

pub use clock_place::{ClockPlace, OtherSteps};

use eventfull_core::{CallOwned, ClockRef, PutMapSegment, RunId};
use eventfull_store::{ClockGraph, ClockNames, Store, StoreError};
use eventfull_time::{Clock, ClockError, ClockKey, ClockMap, ClockOrigin, MapSegment, Rate, Tick};
use std::collections::BTreeMap;
use std::sync::Arc;
use ww_si::Magnitude;
use ww_tape::Segment;

/// The key of UTC, the same for every producer: one tick a nanosecond from the Unix epoch.
pub const WALL_CLOCK: ClockKey = ClockKey(ww_tape::UNIX_CLOCK_KEY.get());

/// The key of the host clock every session counted before each had its own ([SessionClock]): the runs of a project
/// saved before are on it.
pub const HOST_CLOCK: ClockKey = ClockKey(0x5357_486f_7374);
/// The producer every run of a session names, and the root of the keys of its clocks.
pub const PRODUCER: &str = "scopewright";

/// A session's host clock: a key of its own and where its tick 0 is in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionClock {
    key: ClockKey,
    wall_zero: Tick,
}

impl SessionClock {
    /// The clock of the session of `record`, whose tick 0 is `wall_zero` on UTC.
    pub fn new(record: [u8; 16], wall_zero: Tick) -> Self {
        let root = ww_tape::api_root_id(PRODUCER);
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
    ///
    /// # Errors
    ///
    /// [ClockError] when the clock cannot be made.
    pub fn clock(&self) -> Result<Clock, ClockError> {
        self.called("host")
    }

    /// The clock as a question names it: every session of a project calls its own "host", this one is "session".
    ///
    /// # Errors
    ///
    /// [ClockError] when the clock cannot be made.
    pub fn named(&self) -> Result<Clock, ClockError> {
        self.called("session")
    }

    fn called(&self, name: &str) -> Result<Clock, ClockError> {
        Clock::with_tick_resolution(self.key, ClockOrigin::Boot, nanoseconds(), name.into())
    }

    /// Its map onto [WALL_CLOCK], from the Unix epoch on.
    pub fn anchor(&self) -> ClockMap {
        ClockMap::offset(self.key, WALL_CLOCK, Tick(self.wall_zero.0.saturating_neg()), Tick(0))
    }
}

/// UTC as a run describes it.
///
/// # Errors
///
/// [ClockError] when the clock cannot be made.
pub fn wall() -> Result<Clock, ClockError> {
    Clock::with_tick_resolution(WALL_CLOCK, ClockOrigin::UnixEpoch, nanoseconds(), "utc".into())
}

/// The rate of a clock that counts nanoseconds.
pub fn nanoseconds() -> Rate {
    Rate::new(Magnitude::pow10(9))
}

/// Whether the place of the tracks on `clock` is estimated: those of a project saved before sessions had clocks of
/// their own, anchored by the file's time.
pub fn is_estimated(clock: ClockKey) -> bool {
    clock == HOST_CLOCK
}

/// Where the clocks of a project's runs sit on the session's clock.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    places: BTreeMap<ClockKey, ClockPlace>,
    names: Arc<ClockNames>,
}

impl Placement {
    /// Whether it goes by `names`.
    pub fn is_named_by(&self, names: &Arc<ClockNames>) -> bool {
        Arc::ptr_eq(&self.names, names)
    }

    /// The same places by `names`, which know the runs begun since.
    pub fn renamed(&self, names: Arc<ClockNames>) -> Self {
        let places = self.places.iter().map(|(clock, place)| (names.renamed(*clock, &self.names), *place)).collect();
        Self { places, names }
    }

    /// [Self::place] of the clock that `clock`, as a comment or a marker keeps it, means; `None` also for one of a
    /// recording that the project does not know.
    pub fn place_of(&self, clock: ClockRef) -> Option<ClockPlace> {
        self.place(self.names.resolve(clock)?)
    }

    /// Where `clock` sits on the session's clock; `None` for a clock with no route to it.
    pub fn place(&self, clock: ClockKey) -> Option<ClockPlace> {
        self.places.get(&clock).copied()
    }

    /// Each clock placed, as a map onto `session`, the session's own: that one has none.
    pub fn maps(&self, session: ClockKey) -> Vec<ClockMap> {
        let others = self.places.iter().filter(|(clock, _)| **clock != session);
        others.map(|(clock, place)| place.map(*clock, session)).collect()
    }
}

/// Where a run sits on the session's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunPlace {
    /// The clock its tracks count.
    pub clock: ClockKey,
    /// Where that clock sits on the session's.
    pub at: ClockPlace,
}

impl RunPlace {
    /// Where a run of the session itself sits on `clock`, the session's: where it counts.
    pub fn own(clock: ClockKey) -> Self {
        Self { clock, at: ClockPlace::SESSION }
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
/// [StoreError] when the graph cannot be read or an anchor cannot be put.
pub fn place(store: &Store, session: SessionClock, file_time: Option<Tick>) -> Result<Placement, StoreError> {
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
///
/// # Errors
///
/// [StoreError] when the graph or a run cannot be read.
pub fn place_read(store: &Store, session: SessionClock, file_time: Option<Tick>) -> Result<Placement, StoreError> {
    let graph = store.clock_graph()?;
    let mut places = BTreeMap::from([(session.key, ClockPlace::SESSION)]);
    for clock in graph.clocks().filter(|clock| *clock != WALL_CLOCK) {
        if let Some(on_wall) = clock_on(&graph, clock, WALL_CLOCK) {
            places.insert(clock, on_wall.seen_from(session.wall_zero));
        }
    }
    if let (false, Some(file_time)) = (graph.has_path(HOST_CLOCK, WALL_CLOCK), file_time)
        && let Some(end) = host_end(store)?
    {
        let on_wall = ClockPlace::starting_at(Tick(file_time.0.saturating_sub(end.0)));
        places.insert(HOST_CLOCK, on_wall.seen_from(session.wall_zero));
    }
    Ok(Placement { places, names: Arc::clone(graph.names()) })
}

/// Puts the one segment of `map` as the project's own.
///
/// # Errors
///
/// [StoreError] when the store refuses the segment.
///
/// # Panics
///
/// When `map` has no segment; a map made by an offset has one.
pub fn put_anchor(store: &Store, map: &ClockMap) -> Result<(), StoreError> {
    store.call(anchor_call(map))?;
    Ok(())
}

/// Where the segment of a file's clock starts: 2^62 ns, about 146 years, before the file's first sample. Every file
/// clock's segment starts there and no other does, so a move puts the segment in place of the one before.
pub const FILE_SEGMENT_FROM: Tick = Tick(i64::MIN / 2);

/// The call that puts the one segment of `map` as the project's own: [put_anchor] makes it as the app, an edit as its actor.
///
/// # Panics
///
/// When `map` has no segment; a map made by an offset has one.
pub fn anchor_call(map: &ClockMap) -> CallOwned {
    let segment: MapSegment = *map.segments().first().expect("an offset map has one segment");
    // the store writes the clocks with their runs
    CallOwned::PutMapSegment(PutMapSegment {
        from: map.from(),
        to: map.to(),
        segment,
        one_way: false,
        from_run: None,
        to_run: None,
    })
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
pub fn placement(graph: &ClockGraph, session: ClockKey) -> Placement {
    let mut places = BTreeMap::from([(session, ClockPlace::SESSION)]);
    for clock in graph.clocks().filter(|clock| *clock != WALL_CLOCK) {
        if let Some(place) = place_on(graph, clock, session) {
            places.insert(clock, place);
        }
    }
    Placement { places, names: Arc::clone(graph.names()) }
}

/// Where `clock` sits on `onto`, any clock of `graph`, whose ticks stand for session times then; `None` without a route from
/// its tick 0.
pub fn clock_on(graph: &ClockGraph, clock: ClockKey, onto: ClockKey) -> Option<ClockPlace> {
    ClockPlace::of_segment(graph.route(clock, onto).ok()?.map.segment_at(Tick(0))?)
}

/// Where `clock` is on `session`'s clock; `None` without a route.
///
/// A session's map starts at the Unix epoch. A clock that counts the time of day has its tick 0 there too, and just
/// before it once the PC's clock was set forward: the first segment then goes on backward.
fn place_on(graph: &ClockGraph, clock: ClockKey, session: ClockKey) -> Option<ClockPlace> {
    clock_on(graph, clock, session).or_else(|| {
        let map = graph.route(clock, session).ok()?.map;
        ClockPlace::of_segment(map.segments().first().filter(|first| first.a0() > Tick(0))?)
    })
}
