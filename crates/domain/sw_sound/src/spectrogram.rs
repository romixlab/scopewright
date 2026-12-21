//! The spectrogram of a sound track (TL-10): eventfull's producer run over the track, its result a run of the same
//! store whose grid track the timeline draws as a heat-map lane.
//!
//! [Spectrogram::begin] registers the result's run with the store; each [Spectrogram::step] reads a bounded batch of
//! the sound and seals the time steps it makes, so the caller reports progress and stops between batches. Once the
//! first time step is written the result shows over its track, over the span of the timeline it was begun for, and the
//! lane grows as the steps come.

use crate::SoundError;
use crate::track::chain;
use eventfull_core::{ClockSpan, RunId, TrackId};
use eventfull_spectrogram::{Producer, Settings, Threads};
use eventfull_store::{Aborted, HeldRun, RunOptions, Store};
use std::sync::Arc;
use sw_capture::Captures;
use ww_si::Count;
use ww_si::units::Sample;

/// How far a spectrogram got: the sound's samples read, of all it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read {
    /// Samples read: every time step they make is written.
    pub read: Count<Sample, u64>,
    /// Samples the sound holds.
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

/// A spectrogram being computed over a sound track of a store.
pub struct Spectrogram {
    store: Arc<Store>,
    /// The sound's run, held open while it is read.
    held: HeldRun,
    input: TrackId,
    producer: Producer,
    /// The span of the timeline the result shows over; `None`: all of it, over what lies below.
    range: Option<ClockSpan>,
    /// Whether the result shows over its track.
    shown: bool,
    /// Whether every sample of the sound was read.
    whole: bool,
}

impl core::fmt::Debug for Spectrogram {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Spectrogram")
            .field("input", &self.input)
            .field("run", &self.run())
            .field("shown", &self.shown)
            .field("whole", &self.whole)
            .finish_non_exhaustive()
    }
}

impl Spectrogram {
    /// Begins the spectrogram of sound track `input` of run `input_run` in `captures`, computed with `settings` on
    /// `threads`, as a run of its store written with `options` that shows over `range` of the timeline: the
    /// span of its input's file on a lane of several (TL-244); `None` shows it over all of it.
    ///
    /// # Errors
    ///
    /// [SoundError::NotSound] for a track that is no sound, [SoundError::Spectrogram] for settings the producer
    /// refuses, [SoundError::Store] when the store refuses the run.
    pub fn begin(
        captures: &Captures,
        (input_run, input): (RunId, TrackId),
        (settings, options): (Settings, RunOptions),
        (range, threads): (Option<ClockSpan>, Threads),
    ) -> Result<Self, SoundError> {
        crate::TrackSound::open(captures, input_run, input)?;
        let store = Arc::clone(captures.store());
        let held = store.read_run(input_run)?;
        let reader = chain(&held, input);
        let producer = Producer::begin_on(&store, input_run, reader, input, settings, options, threads)?;
        Ok(Self { store, held, input, producer, range, shown: false, whole: false })
    }

    /// The result's run.
    pub fn run(&self) -> RunId {
        self.producer.run().id()
    }

    /// The result's grid track, once the first time step is written.
    pub fn track(&self) -> Option<TrackId> {
        self.producer.track()
    }

    /// The result's grid track, as it will be named once the first time step is written.
    pub fn output(&self) -> TrackId {
        eventfull_store::describe::track_def_id(self.producer.def())
    }

    /// Reads at most `samples_max` more of the sound, those a recording still running sealed since included, and writes
    /// the time steps they make, sealed, so the store's readers find them. The result shows over its track once it has one.
    ///
    /// # Errors
    ///
    /// [SoundError::Spectrogram] when the producer fails to read or write, [SoundError::Store] when the store cannot
    /// show the result.
    pub fn step(&mut self, samples_max: Count<Sample, u64>) -> Result<Read, SoundError> {
        let input = match self.held.streams.get_mut(&self.input) {
            Some(input) => input,
            None => &mut self.held.events,
        };
        input.refresh()?;
        let progress = self.producer.catch_up_by(chain(&self.held, self.input), samples_max.get())?;
        self.producer.seal()?;
        self.show()?;
        let read = Read {
            read: Count::new(progress.read),
            total: Count::new(progress.sealed),
            steps: progress.steps,
        };
        self.whole = read.is_done();
        Ok(read)
    }

    /// Shows the result over its track once it has one.
    fn show(&mut self) -> Result<(), SoundError> {
        if let Some(track) = self.producer.track().filter(|_| !self.shown) {
            self.store.put(self.run(), &[track], self.range, Aborted::Refuse)?;
            self.shown = true;
        }
        Ok(())
    }

    /// Closes the result's run: what is written is the whole result. A sound read whole that is shorter than one
    /// frame gets a track without a time step, shown with the producer's note on why. A spectrogram stopped early
    /// closes so too; the caller drops its run where it is not wanted.
    ///
    /// # Errors
    ///
    /// [SoundError::Spectrogram] when the run does not close, [SoundError::Store] when the store cannot show the
    /// result.
    pub fn finish(mut self) -> Result<(), SoundError> {
        if self.whole {
            self.producer.end()?;
            self.show()?;
        }
        self.producer.finish()?;
        Ok(())
    }
}
