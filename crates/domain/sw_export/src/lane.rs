//! A lane read as it shows (FILE-17): the items of a track over a span of session time, from every run that shows there,
//! in pieces, and the stretches nothing was recorded over between them.
//!
//! An export reads a track of items through it, so that what a file holds is what the timeline draws.

pub(crate) mod bank;

use crate::OpenError;
use bank::BankChanges;
use core::num::NonZeroUsize;
use eventfull_store::{Cursor, HoleWhy, StoreError, TimelineItem, TimelineTrack, describe};
use eventfull_time::{Tick, TickSpan, Ticks};
use std::collections::VecDeque;
use sw_capture::{CaptureError, Captures, RunId, TrackId};
use ww_tape::{ItemsOwned, TrackDefOwned, TrackKindOwned};

/// Most items and holes read from the store at once.
const BATCH_MAX: NonZeroUsize = NonZeroUsize::new(1024).expect("not zero");

/// One item of a lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LaneItem {
    /// The run it shows from, whose definition of the track tells what its bytes are.
    pub(crate) run: RunId,
    /// Where it lies, in session time; its start alone for an instant. An item that reaches into the span read is given
    /// whole.
    pub(crate) span: TickSpan,
    /// Its flags, which its track names.
    pub(crate) flags: u32,
    /// Its bytes, of its track's item type.
    pub(crate) payload: Vec<u8>,
}

/// What comes next on a lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LaneEntry {
    /// An item.
    Item(LaneItem),
    /// Nothing was recorded over this span of session time, or it does not read. What held before it is not known in it,
    /// nor after it until the next item.
    Missing(TickSpan),
}

impl LaneEntry {
    /// Where it begins, in session time.
    pub(crate) fn start(&self) -> Tick {
        match self {
            Self::Item(item) => item.span.start(),
            Self::Missing(span) => span.start(),
        }
    }
}

/// A lane being read ([lane]).
#[derive(Debug)]
pub(crate) struct LaneReader {
    cursor: Cursor,
    /// The changes of a bank of signals, which the cursor does not give; `None` for a lane of items.
    changes: Option<BankChanges>,
    /// From the track's clock to the session's.
    shift: Ticks,
    /// The stretches no run shows over, in order, not given yet.
    uncovered: VecDeque<TickSpan>,
    /// Read and not given yet, in order.
    ready: VecDeque<LaneEntry>,
    /// Where the tail of a track still recorded ends: past its last item nothing is known yet.
    open_until: Option<Tick>,
    /// The latest end of what was given.
    last: Option<Tick>,
    /// The stretch from there to `open_until`, once all before it is read.
    tail: Option<TickSpan>,
    span: TickSpan,
    done: bool,
}

/// What `track` is, as the newest run on its lane defines it; `None` for a track no lane shows.
///
/// # Errors
///
/// [CaptureError::Store] when the timeline does not read.
pub(crate) fn lane_def(captures: &Captures, track: TrackId) -> Result<Option<TrackDefOwned>, CaptureError> {
    let lane = captures.store().timeline()?.track(track)?;
    let defined = lane.layers.iter().rev().filter_map(|layer| captures.store().described(layer.run).ok());
    let mut defs = defined.filter_map(|run| run.tracks.values().find(|def| describe::track_def_id(def) == track).cloned());
    Ok(defs.next())
}

/// Whether a track is a bank of digital signals.
pub(crate) fn is_bank(def: &TrackDefOwned) -> bool {
    matches!(def.kind, TrackKindOwned::Levels(_))
}

/// Reads the lane of `track` over `span` of session time; all it shows for `None`.
///
/// # Errors
///
/// [CaptureError::Store] when the timeline does not read, or `track` is a series.
pub(crate) fn lane(captures: &Captures, track: TrackId, span: Option<TickSpan>) -> Result<LaneReader, CaptureError> {
    let lane = captures.store().timeline()?.track(track)?;
    let shift = lane.clock.and_then(|clock| captures.placement().shift(clock)).unwrap_or(Ticks(0));
    let own = span.map(|span| moved(span, Ticks(shift.0.saturating_neg())));
    let cursor = lane.cursor(own)?;
    let reach = own.or_else(|| lane.layers.iter().filter_map(|layer| layer.reach).reduce(TickSpan::hull));
    let reach = reach.unwrap_or_else(|| TickSpan::instant(Tick(0)));
    let uncovered: VecDeque<_> = uncovered(&lane, reach).map(|span| moved(span, shift)).collect();
    let open_until = open_end(&lane, reach).map(|end| moved(TickSpan::instant(end), shift).start());
    let is_bank = lane_def(captures, track)?.is_some_and(|def| is_bank(&def));
    let changes = is_bank.then(|| BankChanges::new(captures.store(), track, bank::shown(&lane, reach)));
    Ok(LaneReader {
        cursor,
        changes,
        shift,
        uncovered,
        ready: VecDeque::new(),
        open_until,
        last: None,
        tail: None,
        span: moved(reach, shift),
        done: false,
    })
}

/// The runs that `track` shows over `span` of session time, all of it for `None`, in time's order, each from the first
/// tick it shows to the last. Between them another run may show.
///
/// # Errors
///
/// As [lane].
pub(crate) fn run_spans(captures: &Captures, track: TrackId, span: Option<TickSpan>) -> Result<Vec<(RunId, TickSpan)>, CaptureError> {
    let lane = captures.store().timeline()?.track(track)?;
    let shift = lane.clock.and_then(|clock| captures.placement().shift(clock)).unwrap_or(Ticks(0));
    let own = span.map(|span| moved(span, Ticks(shift.0.saturating_neg())));
    let reach = own.or_else(|| lane.layers.iter().filter_map(|layer| layer.reach).reduce(TickSpan::hull));
    let Some(reach) = reach else { return Ok(Vec::new()) };
    let mut runs: Vec<(RunId, TickSpan)> = Vec::new();
    for part in lane.coverage(reach) {
        let Some(owner) = part.owner else { continue };
        match runs.iter_mut().find(|(run, _)| *run == owner.run) {
            Some((_, span)) => *span = span.hull(part.span),
            None => runs.push((owner.run, part.span)),
        }
    }
    Ok(runs.into_iter().map(|(run, span)| (run, moved(span, shift))).collect())
}

/// From the first tick that `track` shows of any run to just past the last, in session time; `None` where it shows none.
///
/// # Errors
///
/// [OpenError::Lane] when the timeline does not read.
pub fn reach(captures: &Captures, track: TrackId) -> Result<Option<TickSpan>, OpenError> {
    let runs = run_spans(captures, track, None).map_err(OpenError::Lane)?;
    let Some(all) = runs.into_iter().map(|(_, span)| span).reduce(TickSpan::hull) else {
        return Ok(None);
    };
    Ok(TickSpan::new(all.start(), Tick(all.end().0.saturating_add(1))))
}

impl LaneReader {
    /// The span read, in session time: the one asked for, or all the lane reaches. One still recorded reaches to the
    /// end of time.
    pub(crate) fn span(&self) -> TickSpan {
        self.span
    }

    /// The last stretch missing of a track still recorded: from the last thing read to the end of the span. Nothing is
    /// known of it yet, so it is no loss. `None` until the lane is read to there, and for a track no longer recorded.
    pub(crate) fn tail(&self) -> Option<TickSpan> {
        self.tail
    }

    /// The next entry, in order of start, a missing stretch before an item that starts with it; `None` at the end.
    ///
    /// # Errors
    ///
    /// [StoreError] when a part of the track does not load.
    pub(crate) fn next_entry(&mut self) -> Result<Option<LaneEntry>, StoreError> {
        while self.ready.is_empty() && !self.done {
            self.read()?;
        }
        Ok(self.ready.pop_front())
    }

    /// Reads the next batch into `ready`; at the end what is left of the missing stretches.
    fn read(&mut self) -> Result<(), StoreError> {
        if self.changes.is_some() {
            return self.read_changes();
        }
        let Some(batch) = self.cursor.next_batch(BATCH_MAX)? else {
            self.end();
            return Ok(());
        };
        // Late items may be missing in a backfill's hole, but those that are there hold.
        let holes = batch.holes.iter().filter(|hole| !matches!(hole.why, HoleWhy::Backfill(_)));
        let mut read: Vec<_> = holes.map(|hole| LaneEntry::Missing(moved(hole.span, self.shift))).collect();
        read.extend(batch.items.into_iter().map(|item| LaneEntry::Item(self.placed(item))));
        // stable: a hole stays before the items that start with it
        read.sort_by_key(LaneEntry::start);
        self.give(read);
        Ok(())
    }

    /// Reads the next changes of a bank into `ready`.
    fn read_changes(&mut self) -> Result<(), StoreError> {
        // all the cursor tells of a bank is where nothing was recorded, which no change is needed for
        while let Some(batch) = self.cursor.next_batch(BATCH_MAX)? {
            self.uncovered.extend(batch.holes.iter().map(|hole| moved(hole.span, self.shift)));
            self.uncovered.make_contiguous().sort_by_key(|hole| hole.start());
        }
        let read = self.changes.as_mut().map(|changes| changes.next_batch()).transpose()?.unwrap_or_default();
        if read.is_empty() {
            self.end();
        }
        let shift = self.shift;
        let placed = |item: LaneItem| LaneEntry::Item(LaneItem { span: moved(item.span, shift), ..item });
        self.give(read.into_iter().map(placed).collect());
        Ok(())
    }

    /// Ends the reading: what is left of the missing stretches goes into `ready`.
    fn end(&mut self) {
        self.done = true;
        self.ready.extend(self.uncovered.drain(..).map(LaneEntry::Missing));
        let tail = self.open_until.and_then(|end| TickSpan::new(self.last.unwrap_or(self.span.start()), end));
        self.tail = tail.filter(|tail| !tail.is_instant());
        self.ready.extend(self.tail.map(LaneEntry::Missing));
    }

    /// Puts `read`, in order of start, into `ready`, the missing stretches between.
    fn give(&mut self, read: Vec<LaneEntry>) {
        for entry in read {
            while let Some(gap) = self.uncovered.pop_front_if(|gap| gap.start() <= entry.start()) {
                self.ready.push_back(LaneEntry::Missing(gap));
            }
            let end = match &entry {
                LaneEntry::Item(item) => item.span.end(),
                LaneEntry::Missing(span) => span.end(),
            };
            self.last = self.last.max(Some(end));
            self.ready.push_back(entry);
        }
    }

    /// `item` in session time.
    fn placed(&self, item: TimelineItem) -> LaneItem {
        let start = Tick(item.start);
        let span = TickSpan::new(start, Tick(item.end)).unwrap_or_else(|| TickSpan::instant(start));
        LaneItem {
            run: item.layer,
            span: moved(span, self.shift),
            flags: item.flags,
            payload: item.payload,
        }
    }
}

/// The parts of `range` no run of `lane` shows over, those the lane tells as gaps left out: they come as holes.
fn uncovered(lane: &TimelineTrack, range: TickSpan) -> impl Iterator<Item = TickSpan> {
    let gaps: Vec<TickSpan> = lane.holes(Some(range)).into_iter().map(|hole| hole.span).collect();
    let bare = lane.coverage(range).into_iter().filter(|part| part.owner.is_none()).map(|part| part.span);
    bare.filter(move |bare| !bare.is_instant() && !gaps.iter().any(|gap| gap.intersect(*bare) == Some(*bare)))
}

/// The end of `range` where a run still recorded shows there with no end.
fn open_end(lane: &TimelineTrack, range: TickSpan) -> Option<Tick> {
    let last = lane.coverage(range).pop()?.owner?;
    let mut open = lane.layers.iter().filter(|layer| layer.run == last.run);
    let is_open = open.any(|layer| layer.range.is_some_and(|range| range.span.end() == Tick(i64::MAX)));
    is_open.then_some(range.end())
}

/// `span` moved by `by`, held within the ticks a clock has.
pub(crate) fn moved(span: TickSpan, by: Ticks) -> TickSpan {
    let at = |tick: Tick| Tick(tick.0.saturating_add(by.0));
    TickSpan::new(at(span.start()), at(span.end())).expect("both ends move the same way")
}

/// Several lanes read as one, in order of time. Each is read in pieces, one entry of it waiting.
#[derive(Debug)]
pub(crate) struct LanesReader {
    /// Each lane with its next entry.
    lanes: Vec<(LaneReader, Option<LaneEntry>)>,
    span: TickSpan,
}

/// Reads the lanes of `tracks` together over `span` of session time; for `None` over all that any of them shows, a
/// lane that ends before the others missing from there on.
///
/// # Errors
///
/// As [lane].
pub(crate) fn lanes(captures: &Captures, tracks: &[TrackId], span: Option<TickSpan>) -> Result<LanesReader, CaptureError> {
    let reach = |track: &TrackId| lane(captures, *track, None).map(|lane| lane.span());
    let span = match span {
        Some(span) => span,
        None => {
            let spans: Vec<_> = tracks.iter().map(reach).collect::<Result<_, _>>()?;
            spans.into_iter().reduce(TickSpan::hull).unwrap_or_else(|| TickSpan::instant(Tick(0)))
        }
    };
    let open = |track: &TrackId| {
        let mut lane = lane(captures, *track, Some(span))?;
        let next = lane.next_entry()?;
        Ok((lane, next))
    };
    let lanes = tracks.iter().map(open).collect::<Result<_, CaptureError>>()?;
    Ok(LanesReader { lanes, span })
}

impl LanesReader {
    /// The span read, in session time.
    pub(crate) fn span(&self) -> TickSpan {
        self.span
    }

    /// The next entry of any lane and the number of its lane, counted from 0 in the order given; `None` at the end.
    /// Of two that start together the lane named first goes first.
    ///
    /// # Errors
    ///
    /// As [LaneReader::next_entry].
    pub(crate) fn next_entry(&mut self) -> Result<Option<(usize, LaneEntry)>, StoreError> {
        let waiting = self.lanes.iter_mut().enumerate();
        let starts = waiting.filter_map(|(at, (lane, next))| Some((next.as_ref()?.start(), at, lane, next)));
        let Some((_, at, lane, next)) = starts.min_by_key(|(start, at, ..)| (*start, *at)) else {
            return Ok(None);
        };
        let after = lane.next_entry()?;
        Ok(core::mem::replace(next, after).map(|entry| (at, entry)))
    }
}

/// The crate and the name of the type `def`'s items are of; `None` where they have none, as those of a series.
pub(crate) fn item_type(def: &TrackDefOwned) -> Option<(&str, &str)> {
    let ty = match &def.items {
        ItemsOwned::ShrinkWrap(ty) => ty,
        ItemsOwned::WireWeaver { item, .. } => item.as_ref()?,
        _ => return None,
    };
    Some((&ty.krate.crate_id, &ty.path))
}
