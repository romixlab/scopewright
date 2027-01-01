//! The items of a track as its lane shows them: the stretch of each run that shows, in order of time.

use crate::bands::Items;
use eventfull_core::RunId;
use eventfull_store::{
    HeldRun, HoleWhy, JoinedReads, LateRead, Store, StoreError, StoreSnapshot, TimelineTrack, TrackFacts, TrackSnapshot,
};
use eventfull_time::{ClockKey, Tick, TickSpan};
use eventfull_view::events::{EventLayer, EventLayers};
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::{Arc, Mutex, PoisonError};

/// The items of one track over all runs that show, as [with_lane] gives them.
pub struct Lane<'r> {
    layers: Vec<EventLayer<'r>>,
    /// The run of each layer.
    runs: Vec<RunId>,
    /// The run that each run of late items belongs to.
    late: BTreeMap<RunId, RunId>,
    /// The stretches nothing is known of, in order.
    gaps: Vec<TickSpan>,
    /// Up to where the run written now is written.
    edge: Option<Tick>,
}

/// Where the runs of a track end, for [with_lane].
#[derive(Debug, Default)]
pub struct RunEnds {
    /// Where the closed runs end, kept: finding it reads the last piece of each of their tracks.
    closed: BTreeMap<(RunId, ClockKey), Option<Tick>>,
    recorded: RecordedTo,
}

/// Up to where the runs written now are recorded, on the clock of the lanes: what a frame says of a run whose writer says
/// nothing itself. Its clones share it.
#[derive(Clone, Debug, Default)]
pub struct RecordedTo(Arc<Mutex<Option<Tick>>>);

impl RecordedTo {
    /// Notes that they are recorded up to `to`; `None` where nothing is known of it.
    pub fn set(&self, to: Option<Tick>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = to;
    }

    fn get(&self) -> Option<Tick> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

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
    let mut runs = Runs::of(store, facts)?;
    for stretch in &mut stretches {
        runs.bound(&track, stretch, ends)?;
    }
    let mut lane = Lane {
        layers: Vec::new(),
        runs: Vec::new(),
        late: BTreeMap::new(),
        gaps: gaps(&track),
        edge: None,
    };
    for stretch in stretches.iter().filter(|stretch| stretch.to.is_none_or(|to| to > stretch.from)) {
        let run = stretch.run;
        if runs.open(run).is_some() {
            // what the writer said of the track, else of the run, as the timeline's own lanes take it
            let said = store.covered_of(run, facts.id, facts.clock).or_else(|| store.covered(run, facts.clock));
            lane.edge = said.or_else(|| ends.recorded.get());
        }
        let Some(reads) = runs.reads(run)? else { continue };
        lane.late.extend(reads.late().into_iter().flat_map(|late| late.runs()).map(|late| (late, run)));
        lane.layers
            .push(EventLayer::placed(reads, track.place(run), stretch.from.0, stretch.to.map(|to| to.0))?);
        lane.runs.push(run);
    }
    read(&lane)
}

/// The runs that the items of one track are read from.
struct Runs<'s> {
    store: &'s Store,
    facts: &'s TrackFacts,
    /// The runs written now, for a track that one of them writes.
    written: Option<StoreSnapshot>,
    closed: BTreeMap<RunId, HeldRun>,
}

impl<'s> Runs<'s> {
    fn of(store: &'s Store, facts: &'s TrackFacts) -> Result<Self, StoreError> {
        let written = if facts.live { Some(store.snapshot()?) } else { None };
        Ok(Self { store, facts, written, closed: BTreeMap::new() })
    }

    /// The track in `run`, where it is written now.
    fn open(&self, run: RunId) -> Option<&TrackSnapshot> {
        self.written.as_ref()?.runs.get(&run)?.tracks.get(&self.facts.id)
    }

    /// Reads the run of `stretch`, a stretch of `track`, and ends the stretch where that run ends. One written now has no
    /// end yet.
    fn bound(&mut self, track: &TimelineTrack, stretch: &mut Stretch, ends: &mut RunEnds) -> Result<(), StoreError> {
        let run = stretch.run;
        if self.open(run).is_some() {
            return Ok(());
        }
        let held = match self.closed.entry(run) {
            Entry::Occupied(held) => held.into_mut(),
            Entry::Vacant(free) => free.insert(self.store.read_run(run)?),
        };
        // a value holds no longer than its run was recorded, the last tick included
        let past = ends.of(held, (run, self.facts.clock))?.map(|end| end.0.saturating_add(1));
        let past = past.map(|end| Tick(track.place(run).map_or(end, |place| place.bound(end))));
        stretch.to = match (stretch.to, past) {
            (Some(to), Some(past)) => Some(to.min(past)),
            (to, past) => to.or(past),
        };
        Ok(())
    }

    /// The items of the track in `run`, those that came late in place as far as a frame reads them; `None` for a run that
    /// was not read.
    fn reads(&self, run: RunId) -> Result<Option<JoinedReads<'_>>, StoreError> {
        let own = match (self.open(run), self.closed.get(&run)) {
            (Some(open), _) => open.reads(Arc::clone(self.store.cache()))?,
            (None, Some(held)) => held.chain_of(self.facts.id).event_reads(self.facts.id)?,
            (None, None) => return Ok(None),
        };
        let late = self.store.late(run, self.facts.id, LateRead::Frame(whole()))?;
        Ok(Some(JoinedReads::new(run, own, late)))
    }
}

/// All of time.
fn whole() -> TickSpan {
    TickSpan::instant(Tick(i64::MIN)).hull(TickSpan::instant(Tick(i64::MAX)))
}

/// The stretches that the runs of `track` show over, in order, neighbours of one run joined.
fn stretches(track: &TimelineTrack) -> Vec<Stretch> {
    let mut out: Vec<Stretch> = Vec::new();
    for part in track.coverage(whole()) {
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
    /// None known yet; the runs written now are recorded as far as `recorded` says.
    pub fn within(recorded: &RecordedTo) -> Self {
        Self { closed: BTreeMap::new(), recorded: recorded.clone() }
    }

    fn of(&mut self, held: &HeldRun, key: (RunId, ClockKey)) -> Result<Option<Tick>, StoreError> {
        if let Some(end) = self.closed.get(&key) {
            return Ok(*end);
        }
        let end = held.ends()?.get(&key.1).copied();
        self.closed.insert(key, end);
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

    /// The run of the layer that shows the item at `place`, for a late item too.
    pub(crate) fn run_of(&self, place: u64) -> Option<RunId> {
        let run = self.layers().item(place).ok().flatten().map(|(run, _)| run);
        // only the run written now has items that do not read yet, and it shows last
        run.map(|run| self.late.get(&run).copied().unwrap_or(run)).or_else(|| self.runs.last().copied())
    }

    /// The run that holds the item at `place` and its number there, for an item that keeps them.
    pub(crate) fn sealed_at(&self, place: u64) -> Option<(RunId, u64)> {
        let (run, number) = self.layers().item(place).ok()??;
        let layer = self.layers.iter().find(|layer| layer.reads().run_reads().run() == run);
        let is_sealed = match layer {
            Some(layer) => number < layer.reads().run_reads().own().open_first(),
            // items that come late to the run written now may still be numbered anew
            None => self.edge.is_none(),
        };
        is_sealed.then_some((run, number))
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
