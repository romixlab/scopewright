//! An operator on a series track (TL-283): eventfull's series operators (its AX-35) run over any series track of the
//! store (a sound, an ADC, a pair of currents), its result a run of the same store whose series track the timeline
//! draws as a lane of its own. Taking one channel is the first operator.
//!
//! [Operator::begin] registers the result's run with the store, and [Operator::show] shows it over its track, over the
//! span of the timeline it was begun for; each [Operator::step] reads what the input holds since, the samples its writer has not
//! sealed yet included, so a run still written is followed as it grows. Once that run ended, [Operator::show_over] shows the result over what the run covers.
//! [Operator::of_run] finds a result again in a project opened later.

use super::{Recorded, edge, recorded};
use eventfull_core::{ClockSpan, FactRef, RunId, TrackId};
use eventfull_series_op::{Error, PRODUCER, Producer};
use eventfull_store::{Aborted, HeldRun, RunClosed, RunOptions, Store, StoreError, describe};
use std::sync::Arc;
use ww_si::Count;
use ww_si::units::Sample;

pub use eventfull_series_op::{Op, SettingsOwned as OperatorSettings};

/// How far a result got: the input's samples read, of those it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperatorRead {
    /// Samples of the input read: what they make is written.
    pub read: Count<Sample, u64>,
    /// Samples the input holds, those its writer has not sealed yet included.
    pub held: Count<Sample, u64>,
}

/// An operator's result being written.
pub struct Operator {
    store: Arc<Store>,
    /// The input's run, held open while it is read.
    held: HeldRun,
    input: TrackId,
    producer: Producer,
    track: TrackId,
    /// The span of the timeline [Self::show] shows it over; `None`: all of it.
    range: Option<ClockSpan>,
    /// The puts that show the result; none before [Self::show].
    shown: Vec<FactRef>,
}

impl core::fmt::Debug for Operator {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        recorded::debug(f, "Operator", (self.input, self.run(), self.track))
    }
}

impl Operator {
    /// Begins the operator `settings` name over series track `input` of run `input_run` in `store`, as a run of `store`
    /// written with `options`. [Self::show] shows it over `range` of the timeline, or all of it when `None`.
    ///
    /// # Errors
    ///
    /// [Error::Input] for a track the operator does not read, [Error::Settings] for settings it refuses, [Error::Store]
    /// when the store refuses the run.
    pub fn begin(
        store: &Arc<Store>,
        (input_run, input): (RunId, TrackId),
        (settings, options): (&OperatorSettings, RunOptions),
        range: Option<ClockSpan>,
    ) -> Result<Self, Error> {
        let held = store.read_run(input_run)?;
        let producer = Producer::begin(store, &[(input_run, held.chain_of(input), input)], settings, options)?;
        let track = producer.track();
        Ok(Self {
            store: Arc::clone(store),
            held,
            input,
            producer,
            track,
            range,
            shown: Vec::new(),
        })
    }

    /// The result's run.
    pub fn run(&self) -> RunId {
        self.producer.run().id()
    }

    /// The result's series track.
    pub fn track(&self) -> TrackId {
        self.track
    }

    /// Samples written so far.
    pub fn written(&self) -> Count<Sample, u64> {
        Count::new(self.producer.written())
    }

    /// Reads the input's samples since the last step, those its writer added meanwhile included, and writes what they
    /// make: the store's readers find it at once, before a chunk holds it. The run's live edge moves with it.
    ///
    /// # Errors
    ///
    /// [Error] when the input cannot be read or a sample not written.
    pub fn step(&mut self) -> Result<OperatorRead, Error> {
        if let Some(error) = self.store.refresh_held(&mut self.held).failed {
            return Err(error.into());
        }
        let progress = self.producer.catch_up(&[self.held.chain_of(self.input)])?;
        let read = OperatorRead {
            read: Count::new(progress.read),
            held: Count::new(progress.sealed),
        };
        // a sample is written as it is read
        let edge = edge::sample_before(self.held.chain_of(self.input), self.input, (read.read, Count::new(0)))?;
        if let Some(edge) = edge {
            self.producer.run().cover_to(&self.producer.source().clock, edge);
        }
        Ok(read)
    }

    /// Shows the result over its track, over the range it was begun for, however little it holds; one that shows already
    /// stays as it is.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store refuses the put.
    pub fn show(&mut self) -> Result<(), StoreError> {
        if self.shown.is_empty() {
            self.shown.push(self.store.put(self.run(), &[self.track], self.range, Aborted::Refuse)?);
        }
        Ok(())
    }

    /// Shows the result over `ranges` of the timeline alone, in place of where it shows now; none leaves it as it is.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store refuses a put.
    pub fn show_over(&mut self, ranges: &[ClockSpan]) -> Result<(), StoreError> {
        if ranges.is_empty() {
            return Ok(());
        }
        let puts = ranges.iter().map(|range| self.store.put(self.run(), &[self.track], Some(*range), Aborted::Refuse));
        let puts = puts.collect::<Result<Vec<_>, _>>()?;
        for put in core::mem::replace(&mut self.shown, puts) {
            self.store.withdraw(put, &[self.track])?;
        }
        Ok(())
    }

    /// Closes the result's run: what is written is the whole result. A result stopped early closes so too; the caller
    /// drops its run where it is not wanted.
    ///
    /// # Errors
    ///
    /// [Error] when the rest is not written or the run does not close.
    pub fn finish(self) -> Result<RunClosed, Error> {
        self.producer.finish()
    }

    /// The result that run `run` of `store` holds; `None` for a run of another producer, or one whose record names no
    /// series input or settings this version reads.
    pub fn of_run(store: &Store, run: RunId) -> Option<Recorded<OperatorSettings>> {
        let (input, settings) = recorded::input_of::<OperatorSettings>(store, run, PRODUCER)?;
        let described = store.described(run).ok()?;
        let track = described.tracks.values().next().map(describe::track_def_id)?;
        let written = store.read_run(run).ok()?.chain_of(track).sealed_end(track).ok()?.items;
        Some(Recorded { input, settings, track, written })
    }
}
