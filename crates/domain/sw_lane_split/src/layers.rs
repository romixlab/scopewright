//! The items of a track as its lane shows them: the stretch of each run that shows, in order of time.

use crate::bands::Items;
use eventfull_core::RunId;
use eventfull_store::{HeldRun, HoleWhy, Store, StoreError, TimelineTrack, TrackFacts};
use eventfull_time::{ClockKey, Tick, TickSpan};
use eventfull_view::events::{EventLayer, EventLayers};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The items of one track over all runs that show, as [with_lane] gives them.
pub struct Lane<'r> {
    layers: Vec<EventLayer<'r>>,
    /// The run of each layer.
    runs: Vec<RunId>,
    /// The stretches nothing is known of, in order.
    gaps: Vec<TickSpan>,
    /// Up to where the run written now is written.
    edge: Option<Tick>,
}

/// Where the closed runs end, kept: finding it reads the last piece of each of their tracks.
#[derive(Debug, Default)]
pub struct RunEnds(BTreeMap<(RunId, ClockKey), Option<Tick>>);

/// A stretch of the lane that one run shows over: to no end for one that reaches the end of the track.
struct Stretch {
    run: RunId,
    from: Tick,
    to: Option<Tick>,
}

/// Gives `read` the items of the track `facts` of `store`, as its merged lane shows them.
///
/// # Errors
///
/// The store does not read, or `read` fails.
pub fn with_lane<R>(
    store: &Store,
    facts: &TrackFacts,
    ends: &mut RunEnds,
    read: impl FnOnce(&Lane<'_>) -> Result<R, StoreError>,
) -> Result<R, StoreError> {
    let track = store.timeline()?.lane(facts.lane())?;
    let mut stretches = stretches(&track);
    let written = if facts.live { Some(store.snapshot()?) } else { None };
    let open = |run: &RunId| written.as_ref().and_then(|all| all.runs.get(run)?.tracks.get(&facts.id));
    let mut closed: BTreeMap<RunId, HeldRun> = BTreeMap::new();
    for stretch in stretches.iter_mut().filter(|stretch| open(&stretch.run).is_none()) {
        let run = stretch.run;
        if !closed.contains_key(&run) {
            closed.insert(run, store.read_run(run)?);
        }
        let end = match closed.get(&run) {
            Some(held) => ends.of(held, (run, facts.clock))?,
            None => None,
        };
        // a value holds no longer than its run was recorded, the last tick included
        let past = end
            .map(|end| end.0.saturating_add(1))
            .map(|end| track.place(run).map_or(end, |place| place.bound(end)));
        stretch.to = match (stretch.to, past.map(Tick)) {
            (Some(to), Some(past)) => Some(to.min(past)),
            (to, past) => to.or(past),
        };
    }
    let mut lane = Lane {
        layers: Vec::new(),
        runs: Vec::new(),
        gaps: gaps(&track),
        edge: None,
    };
    for stretch in stretches.iter().filter(|stretch| stretch.to.is_none_or(|to| to > stretch.from)) {
        let run = stretch.run;
        let reads = match (open(&run), closed.get(&run)) {
            (Some(open), _) => {
                lane.edge = store.covered_of(run, facts.id, facts.clock);
                open.reads(Arc::clone(store.cache()))?
            }
            (None, Some(held)) => held.chain_of(facts.id).event_reads(facts.id)?,
            (None, None) => continue,
        };
        lane.layers
            .push(EventLayer::placed(reads, track.place(run), stretch.from.0, stretch.to.map(|to| to.0))?);
        lane.runs.push(run);
    }
    read(&lane)
}

/// The stretches that the runs of `track` show over, in order, neighbours of one run joined.
fn stretches(track: &TimelineTrack) -> Vec<Stretch> {
    let whole = TickSpan::instant(Tick(i64::MIN)).hull(TickSpan::instant(Tick(i64::MAX)));
    let mut out: Vec<Stretch> = Vec::new();
    for part in track.coverage(whole) {
        let Some(owner) = part.owner.filter(|owner| owner.state.reads()) else {
            continue;
        };
        let to = Some(part.span.end()).filter(|end| *end != Tick(i64::MAX));
        match out.last_mut().filter(|last| last.run == owner.run && last.to == Some(part.span.start())) {
            Some(last) => last.to = to,
            None => out.push(Stretch { run: owner.run, from: part.span.start(), to }),
        }
    }
    out
}

/// The stretches that `track` tells as not recorded, in order.
fn gaps(track: &TimelineTrack) -> Vec<TickSpan> {
    let holes = track.holes(None).into_iter();
    let mut gaps: Vec<TickSpan> = holes.filter(|hole| hole.why == HoleWhy::Gap).map(|hole| hole.span).collect();
    gaps.sort_by_key(|gap| gap.start());
    gaps
}

impl RunEnds {
    fn of(&mut self, held: &HeldRun, key: (RunId, ClockKey)) -> Result<Option<Tick>, StoreError> {
        if let Some(end) = self.0.get(&key) {
            return Ok(*end);
        }
        let end = held.ends()?.get(&key.1).copied();
        self.0.insert(key, end);
        Ok(end)
    }
}

impl<'r> Lane<'r> {
    /// Its layers, for a graph of its numbers.
    pub fn layers(&self) -> EventLayers<'_, 'r> {
        EventLayers::Many(&self.layers)
    }

    /// The run of each layer, in their order.
    pub fn runs(&self) -> &[RunId] {
        &self.runs
    }

    /// The stretches nothing is known of, in order.
    pub fn gaps(&self) -> &[TickSpan] {
        &self.gaps
    }

    /// Up to where the run written now is written; `None` for a track no run writes.
    pub fn edge(&self) -> Option<Tick> {
        self.edge
    }

    /// The run of the item at `place`.
    pub(crate) fn run_of(&self, place: u64) -> Option<RunId> {
        let sealed = self.sealed_at(place).map(|(run, _)| run);
        // only the run written now has items that are not sealed, and it shows last
        sealed.or_else(|| self.runs.last().copied())
    }

    /// The run of the item at `place` and its place there, for an item that keeps it.
    pub(crate) fn sealed_at(&self, place: u64) -> Option<(RunId, u64)> {
        let (layer, own) = self.layers().sealed_at(place)?;
        Some((*self.runs.get(layer)?, own))
    }

    pub(crate) fn with_payload<R>(&self, place: u64, read: impl FnOnce(&[u8]) -> R) -> Result<Option<R>, StoreError> {
        self.layers().with_payload(place, read)
    }
}

impl Items for Lane<'_> {
    type Error = StoreError;

    fn places(&self) -> (u64, u64) {
        let end = self.layers().end_ordinal();
        (self.layers().first_ordinal().unwrap_or(end), end)
    }

    fn at_or_after(&self, tick: Tick) -> Result<u64, StoreError> {
        self.layers().lower_bound(tick.0)
    }

    fn start(&self, place: u64) -> Result<Option<Tick>, StoreError> {
        Ok(self.layers().start(place)?.map(Tick))
    }

    fn held_to(&self, place: u64, start: Tick) -> Option<Tick> {
        let layer = self.layers().held_to(place).map(Tick);
        // an item newer than what the writer said of the track holds at its own tick
        let known = layer.or(self.edge.map(|edge| edge.max(start)));
        let gap = self.gaps.get(self.gaps.partition_point(|gap| gap.start() <= start)).map(|gap| gap.start());
        match (known, gap) {
            (Some(known), Some(gap)) => Some(known.min(gap)),
            (known, gap) => known.or(gap),
        }
    }
}
