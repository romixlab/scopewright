//! Where the items of a run's tracks are read from, and the items of one track before the late ones join them.

use crate::ReadError;
use crate::bank::Bank;
use crate::series::Series;
use core::ops::Range;
use eventfull_core::{ItemRef, RunId, TrackId};
use eventfull_store::{ChunkCache, EventItem, EventReads, HeldRelations, RunReader, RunSnapshot, StoreError};
use std::sync::Arc;
use ww_si::Magnitude;
use ww_tape::{Ratio64, TrackDefOwned, TrackKindOwned};

/// What a run holds, as its tracks are read from it.
#[derive(Debug)]
pub enum TrackSource {
    /// The events tracks of a run while it is written: its final chunks and its open items.
    Written {
        /// The run, as it was when the snapshot was taken.
        run: RunSnapshot,
        /// Its chunks are read through it.
        cache: Arc<ChunkCache>,
    },
    /// A run as the project holds it, saved or not. It has every track of a run that closed, and the series and the banks
    /// of signals of one still written.
    Stored {
        /// The run.
        run: RunId,
        /// Its reader, and that of the run its late items went to.
        held: Box<HeldRelations>,
    },
}

/// One track of a source, before its items are read in order.
pub(crate) struct Opened<'r> {
    pub(crate) main: Option<TrackItems<'r>>,
    /// The items that came late, by start.
    pub(crate) late: Vec<EventItem>,
    /// What names an item of the track, and a late one, their ordinals left out.
    pub(crate) names: ItemRef,
    pub(crate) late_names: ItemRef,
    /// How many of the late items are final.
    pub(crate) late_final: u64,
}

impl TrackSource {
    /// The track `track` with at most `late_max` late items; `None` when the run has no such track.
    pub(crate) fn track(&self, track: TrackId, late_max: usize) -> Result<Option<Opened<'_>>, ReadError> {
        match self {
            Self::Written { run, cache } => written(run, cache, track, late_max),
            Self::Stored { run, held } => stored((*run, held), track, late_max),
        }
    }
}

fn written<'r>(run: &'r RunSnapshot, cache: &Arc<ChunkCache>, track: TrackId, late_max: usize) -> Result<Option<Opened<'r>>, ReadError> {
    let main = run.tracks.get(&track);
    let backfill = run.backfill.as_deref().and_then(|run| run.tracks.get(&track).map(|track| (run, track)));
    if main.is_none() && backfill.is_none() {
        return Ok(None);
    }
    let main = main.map(|track| track.reads(Arc::clone(cache))).transpose()?;
    let names = ItemRef { run: run.run, track, ordinal: 0 };
    let main = main.map(|reads| TrackItems::Events { ends: reads.open_first(), reads: Box::new(reads) });
    let mut opened = Opened { main, late: Vec::new(), names, late_names: names, late_final: 0 };
    if let Some((run, track)) = backfill {
        if track.len() > late_max as u64 {
            return Err(ReadError::TooManyLate { max: late_max });
        }
        opened.late = track.items(None, cache)?.items;
        opened.late_names.run = run.run;
        opened.late_final = track.sealed_items();
    }
    Ok(Some(opened))
}

fn stored((id, held): (RunId, &HeldRelations), track: TrackId, late_max: usize) -> Result<Option<Opened<'_>>, ReadError> {
    let run = held.run();
    let chain = run.chain_of(track);
    let def = chain.described().track_by_id(track);
    let late = held.backfill().filter(|run| run.events.described().track_by_id(track).is_some());
    if def.is_none() && late.is_none() {
        return Ok(None);
    }
    let main = def.map(|def| stored_items(run, (track, def))).transpose()?;
    let names = ItemRef { run: id, track, ordinal: 0 };
    let mut opened = Opened { main, late: Vec::new(), names, late_names: names, late_final: 0 };
    if let Some(run) = late {
        opened.late = late_items(run, track, late_max)?;
        // late items of a run that tells no id have no name of their own
        if let Some(id) = run.events.described().id {
            opened.late_names.run = id;
            opened.late_final = u64::MAX;
        }
    }
    Ok(Some(opened))
}

/// The items of `track` of `run`, defined as `def`, that did not come late.
fn stored_items<'r>(run: &'r RunReader, (track, def): (TrackId, &TrackDefOwned)) -> Result<TrackItems<'r>, ReadError> {
    let chain = run.chain_of(track);
    Ok(match def.kind {
        TrackKindOwned::Series(_) => TrackItems::Series(Series::open(chain, track, def)?),
        TrackKindOwned::Levels(_) => TrackItems::Bank(Bank::open(run, track)?),
        // every item of a run that closed is final
        _ => TrackItems::Events { reads: Box::new(chain.event_reads(track)?), ends: u64::MAX },
    })
}

/// The items of `track` in the backfill run `run`, refused when they are more than `late_max`, before any is read.
fn late_items(run: &RunReader, track: TrackId, late_max: usize) -> Result<Vec<EventItem>, ReadError> {
    let held = run.events.chunks(track)?.iter().fold(0_u64, |sum, chunk| sum.saturating_add(chunk.count));
    if held > late_max as u64 {
        return Err(ReadError::TooManyLate { max: late_max });
    }
    let read = run.events.items(track, None)?;
    crate::steps::whole(read.stopped.as_slice())?;
    Ok(read.items)
}

/// The items of one track that did not come late, by position: how many are held before each.
pub(crate) enum TrackItems<'r> {
    Events {
        reads: Box<EventReads<'r>>,
        /// The first ordinal that may still move.
        ends: u64,
    },
    Series(Series<'r>),
    Bank(Bank<'r>),
}

/// Items read one after the other.
pub(crate) type ItemIter<'s> = Box<dyn Iterator<Item = Result<EventItem, StoreError>> + 's>;

impl TrackItems<'_> {
    pub(crate) fn len(&self) -> u64 {
        match self {
            Self::Events { reads, .. } => reads.len(),
            Self::Series(series) => series.steps().len(),
            Self::Bank(bank) => bank.len(),
        }
    }

    /// The ticks from one sample to the next; `None` for events, which lie at times of their own.
    pub(crate) fn period(&self) -> Option<Ratio64> {
        match self {
            Self::Events { .. } | Self::Bank(_) => None,
            Self::Series(series) => Some(series.steps().period()),
        }
    }

    /// The position of the first item at `tick` or after it.
    pub(crate) fn lower_bound(&self, tick: i64) -> Result<u64, StoreError> {
        match self {
            Self::Events { reads, .. } => reads.lower_bound(tick),
            Self::Series(series) => Ok(series.steps().lower_bound(tick)),
            Self::Bank(bank) => bank.lower_bound(tick),
        }
    }

    /// The start of the item at `position`; `None` past the last.
    pub(crate) fn start(&self, position: u64) -> Result<Option<i64>, StoreError> {
        match self {
            Self::Events { reads, .. } => reads.start(position),
            Self::Series(series) => Ok(series.steps().get(position).map(|step| step.start)),
            Self::Bank(bank) => bank.start(position),
        }
    }

    /// The start of the last item at `tick` or before it.
    pub(crate) fn last_start(&self, tick: i64) -> Result<Option<i64>, StoreError> {
        match self {
            Self::Events { reads, .. } => match reads.last_at_or_before(tick)? {
                Some(ordinal) => reads.start(ordinal),
                None => Ok(None),
            },
            Self::Series(series) => {
                let steps = series.steps();
                let after = tick.checked_add(1).map_or(steps.len(), |after| steps.lower_bound(after));
                Ok(after.checked_sub(1).and_then(|last| steps.get(last)).map(|step| step.start))
            }
            Self::Bank(bank) => bank.last_start(tick),
        }
    }

    /// The start of the last item no other can come before but a late one; `None` when any may still move, as on a
    /// state track that is written.
    pub(crate) fn last_final(&self) -> Result<Option<i64>, StoreError> {
        match self {
            Self::Events { reads, ends } => match reads.end_ordinal().min(*ends).checked_sub(1) {
                Some(ordinal) => reads.start(ordinal),
                None => Ok(None),
            },
            Self::Series(_) | Self::Bank(_) => self.last_start(i64::MAX),
        }
    }

    /// The position of the item of that ordinal; `None` for a sample that was lost.
    pub(crate) fn position(&self, ordinal: u64) -> Result<Option<u64>, StoreError> {
        match self {
            // an event's ordinal is its position
            Self::Events { .. } => Ok(Some(ordinal)),
            Self::Series(series) => Ok(series.steps().position(ordinal)),
            Self::Bank(bank) => bank.position(ordinal),
        }
    }

    pub(crate) fn get(&self, position: u64) -> Result<Option<EventItem>, StoreError> {
        match self {
            Self::Events { reads, .. } => reads.get(position),
            Self::Series(series) => series.iter(position..position.saturating_add(1)).next().transpose(),
            Self::Bank(bank) => bank.get(position),
        }
    }

    pub(crate) fn iter(&self, positions: Range<u64>) -> ItemIter<'_> {
        match self {
            Self::Events { reads, .. } => Box::new(reads.iter_items(positions)),
            Self::Series(series) => Box::new(series.iter(positions)),
            Self::Bank(bank) => bank.iter(positions),
        }
    }

    /// Whether the ordinal of `item` stays its own: a sample's number never moves, nor that of a change of a signal.
    pub(crate) fn is_final(&self, item: &EventItem) -> bool {
        match self {
            Self::Events { ends, .. } => item.ordinal < *ends,
            Self::Series(_) | Self::Bank(_) => true,
        }
    }

    /// What a stored number of `item` is worth in the unit of the track; `None` for an item that is no sample.
    pub(crate) fn scale(&self, item: &EventItem) -> Option<Magnitude> {
        match self {
            Self::Events { .. } | Self::Bank(_) => None,
            Self::Series(series) => series.scale(item.ordinal),
        }
    }
}
