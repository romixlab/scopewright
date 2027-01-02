//! A comparison's store (PLAT-32): the projects it attaches, each placed on UTC by manual map segments of the
//! comparison's own, one per clock that a project anchors on UTC.
//!
//! A project attached shows its runs as layers of the comparison. Two of them that hold the same track hide each
//! other's layers in the merged view, and with them the maps their runs define; a segment of the comparison's own for
//! each clock keeps every one placed, and moving it lines the projects up.

use eventfull_core::{CallOwned, ClockRef, DropMapSegment, EntryRef, ItemRef, Place, ProjectId, PutMapSegment, RunId, TrackId};
use eventfull_store::{Aborted, ClockGraph, Store, StoreError};
use eventfull_time::{At, ClockKey, MapFit, MapSegment, Rounding, Tick, Ticks};
use std::path::Path;
use std::sync::Arc;
use sw_capture::{CaptureError, Captures, RunWithLate};
use sw_session_clock::{WALL_CLOCK, clock_on};
use ww_si::exact_units::Ratio64;

/// Most clocks of one attached project a comparison places.
pub const MEMBER_CLOCKS_MAX: usize = 16;
/// Most pairs of events a fit takes.
pub const FIT_PAIRS_MAX: u64 = 4096;
/// The most a fitted segment strays from a pair it covers: 1 ms.
const FIT_ERROR_MAX: u64 = 1_000_000;

/// A clock an attached project anchors on UTC, and where its tick 0 is in UTC as that project places it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberClock {
    /// The clock.
    pub clock: ClockKey,
    /// Its tick 0 in UTC.
    pub wall_zero: Tick,
}

/// A project a comparison attaches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Its id.
    pub project: ProjectId,
    /// Its clocks anchored on UTC, at most 16.
    pub clocks: Vec<MemberClock>,
    /// Its runs the comparison shows.
    pub runs: Vec<RunId>,
}

impl Member {
    /// The clock of `run` this project anchors on UTC, read through `store`, the comparison's own.
    fn clock_of(&self, store: &Store, run: RunId) -> Result<Option<MemberClock>, CaptureError> {
        let (described, names) = (store.described(run)?, store.clock_names());
        let keys: Vec<ClockKey> = described.clocks.values().map(|clock| names.name(run, clock.key())).collect();
        Ok(self.clocks.iter().find(|placed| keys.contains(&placed.clock)).copied())
    }
}

/// Attaches the project file or folder at `path`, its runs shown here, each of its clocks anchored on UTC placed
/// where that project places it.
///
/// # Errors
///
/// [CaptureError::Store] when the store refuses: no project at `path`, this project's own file, or a call.
pub fn attach(captures: &Captures, path: &Path) -> Result<Member, CaptureError> {
    let project = captures.store().attach(path)?.project;
    if let Some(attached) = captures.store().referenced(project) {
        withdraw_kept_off(captures, (project, &attached))?;
    }
    let member = member(captures, project)?;
    for placed in &member.clocks {
        captures.store().call(put_offset(*placed, Ticks(0)))?;
    }
    Ok(member)
}

/// Takes the puts of runs that the project `attached` keeps off its own timeline back: those of an import that is not
/// over, and those an undo took off there (FILE-2). Gives whether there were any.
fn withdraw_kept_off(captures: &Captures, (project, attached): (ProjectId, &Store)) -> Result<bool, CaptureError> {
    let theirs = attached.project().state();
    let puts = captures.store().project().state().puts;
    let kept_off = puts
        .into_iter()
        .filter(|(at, put)| put.from == Some(project) && sw_capture::is_kept_off(attached, &theirs, at.run));
    let mut changed = false;
    for (at, put) in kept_off {
        captures.store().withdraw(at, &put.tracks.into_iter().collect::<Vec<_>>())?;
        changed = true;
    }
    Ok(changed)
}

/// The projects attached, oldest first.
///
/// # Errors
///
/// [CaptureError::Store] when a run's definitions or a clock graph cannot be read.
pub fn members(captures: &Captures) -> Result<Vec<Member>, CaptureError> {
    let projects: Vec<ProjectId> = captures.store().project().state().references.keys().copied().collect();
    projects.into_iter().map(|project| member(captures, project)).collect()
}

/// The attached project `project`, its clocks placed as its own store places them.
fn member(captures: &Captures, project: ProjectId) -> Result<Member, CaptureError> {
    let state = captures.store().project().state();
    let mut runs: Vec<RunId> = state.puts.iter().filter(|(_, put)| put.from == Some(project)).map(|(at, _)| at.run).collect();
    runs.dedup();
    let clocks = member_clocks(captures, project, &runs)?;
    Ok(Member { project, clocks, runs })
}

/// The clocks of `runs` of the attached project `project` that its own store anchors on the wall clock.
fn member_clocks(captures: &Captures, project: ProjectId, runs: &[RunId]) -> Result<Vec<MemberClock>, CaptureError> {
    let mut clocks: Vec<MemberClock> = Vec::new();
    let Some(store) = captures.store().referenced(project) else {
        return Ok(clocks);
    };
    let graph = store.clock_graph()?;
    // the two projects may name one clock differently: each is asked under its own name
    let names = captures.store().clock_names();
    for run in runs {
        for key in captures.store().described(*run)?.clocks.values().map(eventfull_time::Clock::key) {
            let (clock, theirs) = (names.name(*run, key), graph.names().name(*run, key));
            let known = clocks.iter().any(|placed| placed.clock == clock);
            if known || clocks.len() >= MEMBER_CLOCKS_MAX || !anchored_on_wall(&graph, theirs) {
                continue;
            }
            if let Some(on_wall) = clock_on(&graph, theirs, WALL_CLOCK) {
                // TODO(FILE-38): S2 places a clock with the length of its step
                let wall_zero = on_wall.of_nanoseconds("a comparison")?.zero();
                clocks.push(MemberClock { clock, wall_zero });
            }
        }
    }
    Ok(clocks)
}

/// The calls that place `member` `shift` later than its own project places it, each of its clocks one segment;
/// they drop the segments a fit put after the first.
pub fn shifted(captures: &Captures, member: &Member, shift: Ticks) -> Vec<CallOwned> {
    let mut calls = dropped_after_first(captures, member);
    calls.extend(member.clocks.iter().map(|placed| put_offset(*placed, shift)));
    changing(captures, calls)
}

/// The calls that place `member` by `fitted`, segments from its UTC to the UTC it moves onto: per clock the
/// segments shifted onto it, the first from the clock's own start, the last open.
pub fn fitted(captures: &Captures, member: &Member, fitted: &[MapSegment]) -> Vec<CallOwned> {
    let mut calls = dropped_after_first(captures, member);
    for placed in &member.clocks {
        let on_clock = |at: Tick| Tick(at.0.saturating_sub(placed.wall_zero.0));
        let last = fitted.len().saturating_sub(1);
        for (index, segment) in fitted.iter().enumerate() {
            let (a0, b0) = if index == 0 {
                let b0 = segment.map_line(Tick(0), Rounding::NearestEven).unwrap_or(segment.b0());
                (Tick(placed.wall_zero.0.saturating_neg()), b0)
            } else {
                (on_clock(segment.a0()), segment.b0())
            };
            let a1 = if index == last { None } else { segment.a1().map(on_clock) };
            if let Some(segment) = MapSegment::new(a0, a1, b0, segment.slope(), segment.error()) {
                calls.push(put(placed.clock, segment));
            }
        }
    }
    changing(captures, calls)
}

/// `calls` without the puts of a segment the project holds already, so that an alignment writes, and an undo
/// takes back, only what moves.
fn changing(captures: &Captures, mut calls: Vec<CallOwned>) -> Vec<CallOwned> {
    let (state, names) = (captures.store().project().state(), captures.store().clock_names());
    calls.retain(|call| {
        let CallOwned::PutMapSegment(put) = call else {
            return true;
        };
        let pair = (Some(put.from), Some(put.to));
        let mut held = state
            .segments
            .iter()
            .filter(|((from, to, a0), _)| *a0 == put.segment.a0() && (names.resolve(*from), names.resolve(*to)) == pair);
        !held.any(|(_, held)| held.segment == put.segment && held.one_way == put.one_way)
    });
    calls
}

/// The drops of the segments of `member`'s clocks besides the first, which a fit put.
fn dropped_after_first(captures: &Captures, member: &Member) -> Vec<CallOwned> {
    let (state, names) = (captures.store().project().state(), captures.store().clock_names());
    let mut calls = Vec::new();
    for placed in &member.clocks {
        let first = Tick(placed.wall_zero.0.saturating_neg());
        let pair = (Some(placed.clock), Some(WALL_CLOCK));
        let later = state
            .segments
            .keys()
            .filter(|(from, to, a0)| *a0 != first && (names.resolve(*from), names.resolve(*to)) == pair);
        calls.extend(later.map(|(from, to, a0)| {
            CallOwned::DropMapSegment(DropMapSegment {
                from: from.key,
                to: to.key,
                a0: *a0,
                from_run: from.run,
                to_run: to.run,
            })
        }));
    }
    calls
}

/// When `member`'s first run starts, in UTC as its own project places it; `None` when it has none.
///
/// # Errors
///
/// [CaptureError::Store] when the extents cannot be read.
pub fn start_of(captures: &Captures, member: &Member) -> Result<Option<Tick>, CaptureError> {
    let state = captures.store().project().state();
    let Some(reference) = state.references.get(&member.project) else {
        return Ok(None);
    };
    let starts = reference.extents.iter().filter_map(|extent| {
        let placed = member.clocks.iter().find(|placed| placed.clock == extent.span.clock)?;
        Some(Tick(extent.span.span.start.0.saturating_add(placed.wall_zero.0)))
    });
    Ok(starts.min())
}

/// The attached project that holds comment or marker `entry`, and where its first anchor sits in UTC as that
/// project places it; `None` for an entry of no attached project, or one with no time.
///
/// # Errors
///
/// [CaptureError::Store] when the project or its clock graph cannot be read.
pub fn entry_wall(captures: &Captures, entry: EntryRef) -> Result<Option<(ProjectId, Tick)>, CaptureError> {
    let EntryRef::Project(at) = entry else {
        return Ok(None);
    };
    let Some(store) = captures.store().referenced(at.project) else {
        return Ok(None);
    };
    store.refresh()?;
    let state = store.project().state();
    let Some(anchor) = state.items.get(&entry).and_then(|item| item.anchors.first()) else {
        return Ok(None);
    };
    let tick = match anchor.place {
        Place::At(tick) => tick,
        Place::Span(span) => span.start(),
        // a place of a later revision tells no time this reads
        Place::Unknown(_) => return Ok(None),
    };
    let graph = store.clock_graph()?;
    let clock = graph.names().resolve(ClockRef { key: anchor.clock, run: anchor.run });
    Ok(clock.and_then(|clock| convert(&graph, (clock, tick), WALL_CLOCK)).map(|wall| (at.project, wall)))
}

/// The map from the UTC of `other`'s project to that of `reference`'s, fitted to their events taken in order,
/// the first [FIT_PAIRS_MAX] of each; `None` when either has no event placed.
///
/// # Errors
///
/// [CaptureError::Store] when a track cannot be read.
pub fn fit(
    captures: &Captures,
    reference: (&Member, RunId, TrackId),
    other: (&Member, RunId, TrackId),
) -> Result<Option<Vec<MapSegment>>, CaptureError> {
    let (b, a) = (walls(captures, reference)?, walls(captures, other)?);
    let mut fit = MapFit::new(FIT_ERROR_MAX, Ratio64::ONE);
    let mut segments = Vec::new();
    for (a, b) in a.into_iter().zip(b) {
        // a pair out of order is left out: the map only rises
        if let Ok(Some(closed)) = fit.push(a, b) {
            segments.push(closed);
        }
    }
    if let Ok(Some(open)) = fit.current() {
        segments.push(open);
    }
    Ok((!segments.is_empty()).then_some(segments))
}

/// The starts of the events of track `track` of `run`, the first [FIT_PAIRS_MAX], in UTC as `member`'s project
/// places them.
fn walls(captures: &Captures, (member, run, track): (&Member, RunId, TrackId)) -> Result<Vec<Tick>, CaptureError> {
    let Some(placed) = member.clock_of(captures.store(), run)? else {
        return Ok(Vec::new());
    };
    let Some(store) = captures.store().referenced(member.project) else {
        return Ok(Vec::new());
    };
    let starts = starts_of(&store, run, track)?;
    let walls = starts.into_iter().map(|start| Tick(start.0.saturating_add(placed.wall_zero.0)));
    Ok(walls.collect())
}

/// The starts of the events of track `track` of `run`, the first [FIT_PAIRS_MAX] in order of time, on the track's clock. One
/// that came late is among them in its place.
fn starts_of(store: &Store, run: RunId, track: TrackId) -> Result<Vec<Tick>, StoreError> {
    let read = store.read_joined(run)?;
    let reads = read.events(track)?;
    let first = reads.first().unwrap_or(0);
    let end = reads.end().min(first.saturating_add(FIT_PAIRS_MAX));
    reads.iter_times(first..end)?.map(|times| times.map(|times| Tick(times.start))).collect()
}

/// The run whose tracks hold the items of `run`, one of this store or of an attached project: another one for a run of late
/// items, else `run` itself.
pub fn home_of(captures: &Captures, run: RunId) -> RunId {
    let own = sw_capture::home_of(captures.store(), run);
    if own != run {
        return own;
    }
    // the comparison shows no run of late items, so only the attached project knows whose it is
    let state = captures.store().project().state();
    let attached = state.references.keys().filter_map(|project| captures.store().referenced(*project));
    let mut homes = attached.map(|store| sw_capture::home_of(&store, run));
    homes.find(|home| *home != run).unwrap_or(run)
}

/// Session time `at` of this store as a tick of the clock of `run` that `member` anchors, through this store's
/// clock graph: where the comparison shows it; `None` when the run has no such clock.
///
/// # Errors
///
/// [CaptureError::Store] when the run's definitions or the graph cannot be read.
pub fn on_member(captures: &Captures, member: &Member, run: RunId, at: Tick) -> Result<Option<(ClockKey, Tick)>, CaptureError> {
    let Some(placed) = member.clock_of(captures.store(), run)? else {
        return Ok(None);
    };
    let graph = captures.store().clock_graph()?;
    Ok(convert(&graph, (captures.session().key(), at), placed.clock).map(|tick| (placed.clock, tick)))
}

/// The span of attached run `run` in session time, over every clock its project anchors; `None` for a run of no
/// attached project, or one not placed.
///
/// # Errors
///
/// [CaptureError::Store] when the graph cannot be read.
pub fn attached_span(captures: &Captures, run: RunId) -> Result<Option<(Tick, Tick)>, CaptureError> {
    let graph = captures.store().clock_graph()?;
    let clock = |key| graph.names().name(run, key);
    let state = captures.store().project().state();
    let mut span: Option<(Tick, Tick)> = None;
    for extent in state
        .references
        .values()
        .flat_map(|reference| &reference.extents)
        .filter(|extent| extent.run == run)
    {
        let on = |tick| convert(&graph, (clock(extent.span.clock), tick), captures.session().key());
        if let (Some(start), Some(end)) = (on(extent.span.span.start), on(extent.span.span.end)) {
            span = Some(span.map_or((start, end), |(s, e)| (s.min(start), e.max(end))));
        }
    }
    Ok(span)
}

/// When item `item` of an attached run starts and ends in session time; `None` for a run of no attached project,
/// an item its track does not hold, or a run not placed.
///
/// # Errors
///
/// [CaptureError::Store] when the track or the graph cannot be read.
pub fn attached_item(captures: &Captures, item: ItemRef) -> Result<Option<(Tick, Tick)>, CaptureError> {
    let (members, run) = (members(captures)?, home_of(captures, item.run));
    let Some(member) = members.iter().find(|member| member.runs.contains(&run)) else {
        return Ok(None);
    };
    let Some(placed) = member.clock_of(captures.store(), run)? else {
        return Ok(None);
    };
    let Some(store) = captures.store().referenced(member.project) else {
        return Ok(None);
    };
    let Some(times) = RunWithLate::open(&store, run)?.times_of(item)? else {
        return Ok(None);
    };
    let graph = captures.store().clock_graph()?;
    let on = |tick| convert(&graph, (placed.clock, Tick(tick)), captures.session().key());
    Ok(on(times.start).zip(on(times.end)))
}

/// The store of the attached project that holds run `run`, as this one reads it; `None` for a run of no attached
/// project.
///
/// # Errors
///
/// [CaptureError::Store] when the project cannot be read.
pub fn attached_store(captures: &Captures, run: RunId) -> Result<Option<Arc<Store>>, CaptureError> {
    let members = members(captures)?;
    let member = members.iter().find(|member| member.runs.contains(&run));
    Ok(member.and_then(|member| captures.store().referenced(member.project)))
}

/// `ticks` of attached run `run`, on the clock its project anchors it on, in session time; `None` for a run of no
/// attached project, or one not placed.
///
/// # Errors
///
/// [CaptureError::Store] when the project or the graph cannot be read.
pub fn attached_on_session(captures: &Captures, run: RunId, ticks: (Tick, Tick)) -> Result<Option<(Tick, Tick)>, CaptureError> {
    let members = members(captures)?;
    let Some(member) = members.iter().find(|member| member.runs.contains(&run)) else {
        return Ok(None);
    };
    let Some(placed) = member.clock_of(captures.store(), run)? else {
        return Ok(None);
    };
    let graph = captures.store().clock_graph()?;
    let on = |tick| convert(&graph, (placed.clock, tick), captures.session().key());
    Ok(on(ticks.0).zip(on(ticks.1)))
}

/// Takes what the attached projects added since the last look: their new entries, the runs they began and the
/// tracks their runs grew, each run put over every track it holds now. A run that its project took off its timeline goes,
/// and comes back once it shows there again. Gives whether anything changed.
///
/// # Errors
///
/// [CaptureError::Store] when a project cannot be read or a run not put.
pub fn follow_attached(captures: &Captures) -> Result<bool, CaptureError> {
    let mut changed = captures.store().refresh_references()?;
    let state = captures.store().project().state();
    for project in state.references.keys() {
        let Some(attached) = captures.store().referenced(*project) else {
            continue;
        };
        changed |= withdraw_kept_off(captures, (*project, &attached))?;
        let theirs = attached.project().state();
        for run in sw_capture::runs_on_timeline(&attached, &theirs) {
            let Some(held) = theirs.runs.get(&run) else { continue };
            let put = state.puts.iter().filter(|(at, put)| at.run == run && put.from == Some(*project));
            let shown: Vec<TrackId> = put.flat_map(|(_, put)| put.tracks.iter().copied()).collect();
            // the store shows none of its own
            let own = attached.own_tracks(run)?;
            let seen = |track: &&TrackId| shown.contains(track) || own.contains(track);
            let missing: Vec<TrackId> = held.tracks.iter().filter(|track| !seen(track)).copied().collect();
            if !missing.is_empty() {
                captures.store().put_from(*project, run, &missing, None, Aborted::Allow)?;
                changed = true;
            }
        }
    }
    Ok(changed)
}

/// The store of attached project `project`, as this one reads it.
pub fn attached(captures: &Captures, project: ProjectId) -> Option<Arc<Store>> {
    captures.store().referenced(project)
}

/// Whether `graph` anchors `clock`, not the wall clock itself, on the wall clock in either direction.
fn anchored_on_wall(graph: &ClockGraph, clock: ClockKey) -> bool {
    clock != WALL_CLOCK && (graph.current(clock, WALL_CLOCK).is_some() || graph.current(WALL_CLOCK, clock).is_some())
}

/// The segment that places `placed` `shift` later than its own project does, from its tick at UTC 0 on.
fn put_offset(placed: MemberClock, shift: Ticks) -> CallOwned {
    put(placed.clock, MapSegment::offset(Tick(placed.wall_zero.0.saturating_neg()), Tick(shift.0)))
}

/// The call that puts `segment` from `clock` to UTC.
fn put(clock: ClockKey, segment: MapSegment) -> CallOwned {
    CallOwned::PutMapSegment(PutMapSegment {
        from: clock,
        to: WALL_CLOCK,
        segment,
        one_way: false,
        from_run: None,
        to_run: None,
    })
}

/// `tick` of clock `from` on clock `to` through `graph`; `None` without a path.
fn convert(graph: &ClockGraph, (from, tick): (ClockKey, Tick), to: ClockKey) -> Option<Tick> {
    graph.convert(At::new(from, tick), to, Rounding::NearestEven).ok().map(|on| on.mapped.at.tick)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_late_testkit::LateTrack;

    #[test]
    fn a_fit_takes_an_event_that_came_late_in_its_place() {
        let made = LateTrack::of_texts().close();
        let starts = starts_of(made.captures.store(), made.run, made.track).expect("the track reads");
        assert_eq!(starts, [10, 20, 30, 40].map(Tick));
    }
}
