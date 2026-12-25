//! The spectrogram of a series track of numbers (TL-10, TL-307): eventfull's producer runs over the track, its result a
//! run of the same store whose grid track the timeline draws as a heat-map lane.
//!
//! [Spectrogram::begin] registers the result's run with the store and shows it at once over its track, over the span
//! of the timeline it was begun for: an empty lane that grows as the time steps come. Each [Spectrogram::step] reads a
//! bounded batch of the track, the samples its writer has not sealed yet included, so the caller reports progress and
//! stops between batches, and a recording is followed to its newest sample (TL-315). Once the recording ended,
//! [Spectrogram::show_over] shows it over what the run covers.

use crate::SoundError;
use eventfull_core::{ClockSpan, FactRef, RunId, TrackId};
use eventfull_spectrogram::{Producer, Settings, TRACK_KEY, Threads};
use eventfull_store::{Aborted, HeldRun, RunOptions, Store, StoreError};
use std::sync::Arc;
use sw_capture::Captures;
use ww_si::Count;
use ww_si::units::Sample;
use ww_tape::{TrackDefOwned, TrackKey, TrackKindOwned};

/// How far a spectrogram got: its input's samples read, of all it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read {
    /// Samples read: every time step they make is written.
    pub read: Count<Sample, u64>,
    /// Samples the input holds, those its writer has not sealed yet included.
    pub total: Count<Sample, u64>,
    /// Time steps written so far.
    pub steps: u64,
}

impl Read {
    /// Whether every sample is read.
    pub fn is_done(&self) -> bool {
        self.read.get() >= self.total.get()
    }
}

/// A spectrogram being computed over a series track of a store.
pub struct Spectrogram {
    store: Arc<Store>,
    /// The input's run, held open while it is read.
    held: HeldRun,
    input: TrackId,
    producer: Producer,
    /// The span of the timeline [Self::show] shows it over; `None`: all of it.
    range: Option<ClockSpan>,
    /// The puts that show the result; none before [Self::show].
    shown: Vec<FactRef>,
    /// Whether every sample of the input was read.
    whole: bool,
}

impl core::fmt::Debug for Spectrogram {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Spectrogram")
            .field("input", &self.input)
            .field("run", &self.run())
            .field("whole", &self.whole)
            .finish_non_exhaustive()
    }
}

/// Whether `def` is the track of a spectrogram.
pub fn is_spectrogram(def: &TrackDefOwned) -> bool {
    def.key == TrackKey(TRACK_KEY) && matches!(&def.kind, TrackKindOwned::Series(grid) if grid.axes.len() == 1)
}

impl Spectrogram {
    /// Begins the spectrogram of series track `input` of run `input_run` in `captures`, computed with `settings` on
    /// `threads`, as a run of its store written with `options`. [Self::show] shows it over `range` of the timeline: the
    /// span of its input's file on a lane of several (TL-244); `None` shows it over all of it.
    ///
    /// # Errors
    ///
    /// [SoundError::Spectrogram] for a track that is no series of numbers or settings the producer refuses,
    /// [SoundError::Store] when the store refuses the run or cannot show it.
    pub fn begin(
        captures: &Captures,
        (input_run, input): (RunId, TrackId),
        (settings, options): (Settings, RunOptions),
        (range, threads): (Option<ClockSpan>, Threads),
    ) -> Result<Self, SoundError> {
        let store = Arc::clone(captures.store());
        let held = store.read_run(input_run)?;
        let reader = held.chain_of(input);
        let producer = Producer::begin_on(&store, input_run, reader, input, settings, options, threads)?;
        Ok(Self {
            store,
            held,
            input,
            producer,
            range,
            shown: Vec::new(),
            whole: false,
        })
    }

    /// The result's run.
    pub fn run(&self) -> RunId {
        self.producer.run().id()
    }

    /// The result's grid track, empty until the first time step.
    pub fn track(&self) -> TrackId {
        self.producer.track()
    }

    /// Reads at most `samples_max` more of the input, those a recording still running added since included, sealed or
    /// not, and writes the time steps they make: the store's readers see them at once.
    ///
    /// # Errors
    ///
    /// [SoundError::Spectrogram] when the producer fails to read or write, [SoundError::Store] when the input's run no
    /// longer reads.
    pub fn step(&mut self, samples_max: Count<Sample, u64>) -> Result<Read, SoundError> {
        if let Some(error) = self.store.refresh_held(&mut self.held).failed {
            return Err(error.into());
        }
        let progress = self.producer.catch_up_by(self.held.chain_of(self.input), samples_max.get())?;
        let read = Read {
            read: Count::new(progress.read),
            total: Count::new(progress.sealed),
            steps: progress.steps,
        };
        self.whole = read.is_done();
        Ok(read)
    }

    /// Shows the result over its track, over the range it was begun for, however little it holds; one that shows already
    /// stays as it is.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses the put.
    pub fn show(&mut self) -> Result<(), SoundError> {
        if self.shown.is_empty() {
            let put = self.store.put(self.run(), &[self.track()], self.range, Aborted::Refuse)?;
            self.shown.push(put);
        }
        Ok(())
    }

    /// Shows the result over `ranges` of the timeline alone, in place of where it shows now; none leaves it as it is.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a put.
    pub fn show_over(&mut self, ranges: &[ClockSpan]) -> Result<(), SoundError> {
        if ranges.is_empty() {
            return Ok(());
        }
        let (run, track) = (self.run(), self.track());
        let puts = ranges.iter().map(|range| self.store.put(run, &[track], Some(*range), Aborted::Refuse));
        let puts = puts.collect::<Result<Vec<_>, StoreError>>()?;
        for put in core::mem::replace(&mut self.shown, puts) {
            self.store.withdraw(put, &[track])?;
        }
        Ok(())
    }

    /// Closes the result's run: what is written is the whole result. An input read whole that is shorter than one
    /// frame leaves its track without a time step, with the producer's note on why. A spectrogram stopped early closes
    /// so too; the caller drops its run where it is not wanted.
    ///
    /// # Errors
    ///
    /// [SoundError::Spectrogram] when the run does not close.
    pub fn finish(mut self) -> Result<(), SoundError> {
        if self.whole {
            self.producer.end()?;
        }
        self.producer.finish()?;
        Ok(())
    }
}
