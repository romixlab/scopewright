//! The items of a file, such as the packets of a capture, taken from a reader onto a run of the session (NET-2).
//!
//! The reader says which tracks of events and banks of signals the file holds; [ItemsImport] writes them on the run that
//! [Tapes::begin_import](crate::Tapes::begin_import) prepared, on that run's clock. Nothing shows them until
//! [Tapes::finish_import](crate::Tapes::finish_import) does. The files of any reader that gives these take this way.

use crate::import::{Arrived, ImportRun};
use core::task::{Context, Poll};
use eventfull_feed::{EventRef, FeedSample, LevelsBatch, RunsError, WriteItems};
use eventfull_feed_api::{Gap, HowOwned, Late, RunId as FeedRunId};
use eventfull_feed_store::{OutputError, StoreOutput, StoreRecordings};
use eventfull_reader_api::{BeginError, JobEnd, RecordingOwned, RecordingSink};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::eventfull_core::RunRecordOwned;
use sw_capture::eventfull_store::{RunOptions, Store};
use sw_capture::{Tick, TickSpan};
use ww_si::Bytes;
use ww_tape::{ClockDefOwned, DescribeOwned, ItemNum, SeriesGrid, TrackKindOwned, TrackNum};

/// The record and options for the run, until it begins.
type Next = Arc<Mutex<Option<(RunRecordOwned, RunOptions)>>>;
/// From when to when what is written goes; none before the first.
type Reach = Arc<Mutex<Option<(Tick, Tick)>>>;

/// Takes the one recording of a file in from a reader.
pub struct ItemsImport {
    runs: StoreRecordings,
    /// What the reader found in the file, until it begins.
    due: Option<RecordingOwned>,
    clock: ClockDefOwned,
    reach: Reach,
}

impl ItemsImport {
    /// An import into `store` whose run is `run` and carries `name`, of the recording that the reader `found`.
    /// `may_write` is asked before each write whether the disk has room for it.
    pub fn new(
        (store, name): (Arc<Store>, &str),
        (found, run): (RecordingOwned, ImportRun),
        may_write: impl Fn(Bytes<u64>) -> bool + Send + Sync + 'static,
    ) -> Self {
        let next: Next = Arc::new(Mutex::new(Some((run.record, run.options))));
        let begin = move |_: &RecordingOwned| {
            let given = next.lock().unwrap_or_else(PoisonError::into_inner).take();
            given.ok_or_else(|| refused("The file has more than one recording."))
        };
        Self {
            runs: StoreRecordings::new(store, name, begin).with_room(may_write),
            due: Some(found),
            clock: sw_capture::eventfull_store::describe::clock_to_tape(1, &run.clock),
            reach: Reach::default(),
        }
    }

    /// The run once it came whole, for the session to show.
    pub fn arrived(&self) -> Option<Arrived> {
        let stored = self.runs.stored().first()?;
        let reach = *self.reach.lock().unwrap_or_else(PoisonError::into_inner);
        let (first, last) = reach.unwrap_or((Tick(0), Tick(0)));
        Some(Arrived {
            run: stored.run,
            tracks: stored.tracks.clone(),
            span: TickSpan::new(first, last)?,
            layer: false,
        })
    }
}

fn refused(reason: &str) -> BeginError {
    BeginError::Refused { reason: reason.to_owned() }
}

/// Why `recording` is none of events and banks of signals on one clock, in a sentence; `None` where it is.
pub fn is_no_items(recording: &RecordingOwned) -> Option<&'static str> {
    let is_taken = |def: &TrackKindOwned| matches!(def, TrackKindOwned::Events(_) | TrackKindOwned::Levels(_));
    if recording.clocks.len() != 1 {
        Some("The file counts its times on more than one clock.")
    } else if recording.tracks.is_empty() || !recording.tracks.iter().all(|track| is_taken(&track.def.kind)) {
        Some("The file holds something else than events and digital signals.")
    } else {
        None
    }
}

impl RecordingSink for ItemsImport {
    type Writer = ItemsWriter;

    fn begin(&mut self, recording: &RecordingOwned, tracks: &[TrackNum]) -> Result<(FeedRunId, ItemsWriter), BeginError> {
        let found = self.due.take().ok_or_else(|| refused("The file has more than one recording."))?;
        if found != *recording {
            return Err(refused("The file changed while it was read."));
        }
        if let Some(why) = is_no_items(recording) {
            return Err(refused(why));
        }
        let (run, out) = self.runs.begin(recording, tracks)?;
        let writer = ItemsWriter {
            out,
            clock: self.clock.clone(),
            banks: BTreeSet::new(),
            reach: Arc::clone(&self.reach),
        };
        Ok((run, writer))
    }

    fn end(&mut self, writer: ItemsWriter, how: &HowOwned) -> Result<(), RunsError> {
        self.runs.end(writer.out, how)
    }

    fn close(&mut self, over: JobEnd<'_>) -> Result<(), RunsError> {
        self.runs.close(over)
    }
}

/// Writes the tracks of a file on the run's own clock instead of the reader's, and keeps how far they reach.
///
/// The run gets the definitions the reader brings, whatever crate they are of; one it carries already stays as it is.
pub struct ItemsWriter {
    out: StoreOutput,
    /// The clock of the run.
    clock: ClockDefOwned,
    /// The tracks that are banks of signals.
    banks: BTreeSet<TrackNum>,
    reach: Reach,
}

impl ItemsWriter {
    /// Says that something from `start` to `end` is written.
    fn reached(&self, (start, end): (Tick, Tick)) {
        let mut reach = self.reach.lock().unwrap_or_else(PoisonError::into_inner);
        let (first, last) = reach.unwrap_or((start, end));
        *reach = Some((first.min(start), last.max(end)));
    }
}

impl WriteItems for ItemsWriter {
    type Error = OutputError;

    fn poll_room(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), OutputError>> {
        self.out.poll_room(cx)
    }

    fn define(&mut self, definition: &DescribeOwned) -> Result<(), OutputError> {
        match definition {
            // both count nanoseconds from the start of the file
            DescribeOwned::Clock(clock) => {
                self.out.define(&DescribeOwned::Clock(ClockDefOwned { number: clock.number, ..self.clock.clone() }))
            }
            other => {
                if let DescribeOwned::Track(def) = other
                    && matches!(def.kind, TrackKindOwned::Levels(_))
                {
                    self.banks.insert(def.number);
                }
                self.out.define(other)
            }
        }
    }

    fn restart(&mut self, track: TrackNum) -> Result<(), OutputError> {
        self.out.restart(track)
    }

    fn begin_track(&mut self, track: TrackNum, first_item: ItemNum) -> Result<ItemNum, OutputError> {
        self.out.begin_track(track, first_item)
    }

    fn push(&mut self, track: TrackNum, item: EventRef<'_>) -> Result<(), OutputError> {
        let (start, end) = (item.start, item.end);
        self.out.push(track, item)?;
        self.reached((start, end));
        Ok(())
    }

    fn push_levels(&mut self, batch: &LevelsBatch) -> Result<(), OutputError> {
        self.out.push_levels(batch)?;
        self.reached((batch.from, batch.to));
        Ok(())
    }

    fn start_samples(&mut self, track: TrackNum, grid: SeriesGrid) -> Result<(), OutputError> {
        self.out.start_samples(track, grid)
    }

    fn push_flagged<T: FeedSample>(&mut self, track: TrackNum, values: &[T], flags: u32) -> Result<(), OutputError> {
        self.out.push_flagged(track, values, flags)
    }

    fn gap(&mut self, gap: Gap) -> Result<(), OutputError> {
        self.out.gap(gap)
    }

    fn mark(&mut self, track: TrackNum, until: Tick) -> Result<(), OutputError> {
        self.out.mark(track, until)?;
        // the signals of a bank hold up to there without a change
        if self.banks.contains(&track) {
            self.reached((until, until));
        }
        Ok(())
    }

    fn late(&mut self, late: Late) -> Result<(), OutputError> {
        self.out.late(late)
    }

    fn end(&mut self, track: TrackNum, how: &HowOwned) -> Result<(), OutputError> {
        self.out.end(track, how)
    }
}
