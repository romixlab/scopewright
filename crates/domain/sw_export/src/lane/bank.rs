//! The changes of a bank of signals as items of its lane.
//!
//! The store gives the items of a lane from every run that shows there, but not the changes of a bank: those are of its
//! signals. So each stretch a run shows over is read from that run.

use super::{BATCH_MAX, LaneItem};
use eventfull_store::{Store, StoreError, TimelineTrack};
use eventfull_time::{Tick, TickSpan};
use std::collections::VecDeque;
use std::sync::Arc;
use sw_capture::{ClockPlace, RunId, TrackId};
use sw_reader::{PlacedItem, ReadError, TrackReader, TrackSource};

/// What a run shows of a bank, on the bank's clock.
pub(crate) type Shown = (RunId, TickSpan);

/// The runs that show over `range` of `lane`, in order of time, each once for every stretch.
pub(crate) fn shown(lane: &TimelineTrack, range: TickSpan) -> VecDeque<Shown> {
    lane.coverage(range).into_iter().filter_map(|part| Some((part.owner?.run, part.span))).collect()
}

/// What `run` holds of its tracks now.
pub(crate) fn source(store: &Store, run: RunId) -> Result<TrackSource, StoreError> {
    Ok(TrackSource::Stored { run, held: Box::new(store.read_relations(run)?) })
}

/// The bank `track` of `source` on its own clock; `None` where the run has no such track.
pub(crate) fn reader(source: &TrackSource, track: TrackId) -> Result<Option<TrackReader<'_>>, StoreError> {
    // no change of a bank comes late
    TrackReader::open(source, track, ClockPlace::SESSION, usize::MAX).map_err(|error| match error {
        ReadError::Store(error) => error,
        ReadError::TooManyLate { .. } => unreachable!("no number of late items is over the limit"),
        ReadError::Steps(_) => unreachable!("the clock of the session counts nanoseconds"),
    })
}

/// The changes of a bank, read in pieces.
pub(crate) struct BankChanges {
    store: Arc<Store>,
    track: TrackId,
    /// The stretches not read to their end.
    shown: VecDeque<Shown>,
    /// What the run of the first of them holds, once it is read.
    source: Option<TrackSource>,
    /// How many of the changes at its start were given.
    given: usize,
}

impl core::fmt::Debug for BankChanges {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("BankChanges")
            .field("track", &self.track)
            .field("shown", &self.shown)
            .finish_non_exhaustive()
    }
}

impl BankChanges {
    pub(super) fn new(store: &Arc<Store>, track: TrackId, shown: VecDeque<Shown>) -> Self {
        Self { store: Arc::clone(store), track, shown, source: None, given: 0 }
    }

    /// The next changes, on the bank's clock; none at the end.
    pub(super) fn next_batch(&mut self) -> Result<Vec<LaneItem>, StoreError> {
        while let Some((run, span)) = self.shown.front_mut() {
            let source = match &mut self.source {
                Some(source) => source,
                none => none.insert(source(&self.store, *run)?),
            };
            let items = match reader(source, self.track)? {
                Some(reader) => {
                    let items = reader.items(&(span.start()..span.end()))?;
                    items.skip(self.given).take(BATCH_MAX.get()).collect::<Result<Vec<_>, _>>()?
                }
                None => Vec::new(),
            };
            let Some(last) = items.last() else {
                self.shown.pop_front();
                (self.source, self.given) = (None, 0);
                continue;
            };
            // the next piece begins at the tick of the last change, behind those that were given of it
            let at_last = items.iter().rev().take_while(|item| item.start == last.start).count();
            self.given = if last.start == span.start() {
                self.given + at_last
            } else {
                at_last
            };
            *span = TickSpan::new(last.start, span.end()).unwrap_or(*span);
            let run = *run;
            return Ok(items.into_iter().map(|item| lane_item(run, item)).collect());
        }
        Ok(Vec::new())
    }
}

fn lane_item(run: RunId, item: PlacedItem) -> LaneItem {
    let start: Tick = item.start;
    LaneItem {
        run,
        span: TickSpan::instant(start),
        flags: item.flags,
        payload: item.payload,
    }
}
