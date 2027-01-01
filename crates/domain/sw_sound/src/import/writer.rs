//! Writes the samples that come over the feed of a reader on the track the session wants.

use super::fault::{Halted, ImportFault, Shared};
use crate::widen::{Value, Widen};
use crate::write::SILENCE_MAX;
use crate::{SAMPLES_MAX, SoundError, Stored};
use core::any::Any;
use core::task::{Context, Poll};
use eventfull_feed::{EventRef, FeedSample, LevelsBatch, WriteItems};
use eventfull_feed_api::{Gap, HowOwned, Late};
use eventfull_feed_store::StoreOutput;
use eventfull_time::Tick;
use std::sync::Arc;
use ww_si::exact_units::Count;
use ww_si::units::Sample;
use ww_tape::{ClockDefOwned, DescribeOwned, ItemNum, SeriesGrid, TrackDefOwned, TrackNum};

/// `len` as a number of samples.
pub(super) fn samples_of(len: usize) -> Count<Sample, u64> {
    Count::new(u64::try_from(len).expect("a length in memory fits 64 bits"))
}

/// The track of a sound as the session wants it, whatever the reader calls it.
#[derive(Debug, Clone)]
pub(super) struct Wanted {
    /// The clock of the run, under the number of the reader's.
    pub(super) clock: ClockDefOwned,
    /// The track on it, under the number of the reader's.
    pub(super) def: TrackDefOwned,
    /// How the reader stores a sample, and how the track does.
    pub(super) stored: (Stored, Stored),
    pub(super) channels: usize,
}

/// Writes the one track of a sound file: on the run's own clock instead of the reader's, as the type the track has, a hole
/// in the sound as silence. What a file has after its last sample is no hole.
pub struct SoundWriter {
    out: StoreOutput,
    wanted: Wanted,
    has_begun: bool,
    /// The samples written, holes counted, each with every channel.
    written: u64,
    /// Where the next sample goes, from the first of the sound.
    at: u64,
    /// The reader's number of the next sample.
    next: u64,
    shared: Arc<Shared>,
}

impl SoundWriter {
    pub(super) fn new(out: StoreOutput, wanted: Wanted, shared: Arc<Shared>) -> Self {
        Self {
            out,
            wanted,
            has_begun: false,
            written: 0,
            at: 0,
            next: 0,
            shared,
        }
    }

    /// The writer of the run, and the samples written on it.
    pub(super) fn into_output(self) -> (StoreOutput, u64) {
        (self.out, self.written)
    }

    /// Defines the clock and the track, and begins it at the first sample of the sound, which is tick 0 of its clock.
    pub(super) fn begin(&mut self) -> Result<(), Halted> {
        self.define_clock()?;
        self.define_track()?;
        self.begin_samples()
    }

    fn define_clock(&mut self) -> Result<(), Halted> {
        let defined = self.out.define(&DescribeOwned::Clock(self.wanted.clock.clone()));
        defined.map_err(|error| self.shared.halt(error.into()))
    }

    fn define_track(&mut self) -> Result<(), Halted> {
        let defined = self.out.define(&DescribeOwned::Track(self.wanted.def.clone()));
        defined.map_err(|error| self.shared.halt(error.into()))
    }

    fn begin_samples(&mut self) -> Result<(), Halted> {
        if core::mem::replace(&mut self.has_begun, true) {
            return Ok(());
        }
        let (_, scale) = self.wanted.stored.1.layout();
        let begun = self.out.start_samples(self.wanted.def.number, SeriesGrid::start(0, 0, scale));
        begun.map_err(|error| self.shared.halt(error.into()))
    }

    fn other(&self, what: &'static str) -> Halted {
        self.shared.halt(ImportFault::Other(what))
    }

    /// Fails for any track but the one that was found.
    fn check(&self, track: TrackNum) -> Result<(), Halted> {
        if track == self.wanted.def.number {
            Ok(())
        } else {
            Err(self.other("a track that it had not found"))
        }
    }

    /// Writes `values`, whole samples of the sound, `at` samples from its first, and the hole before them.
    pub(super) fn take<T: Value + FeedSample>(&mut self, at: u64, values: &[T]) -> Result<(), Halted> {
        let len = values.len() / self.wanted.channels;
        let end = at.checked_add(samples_of(len).get()).filter(|end| *end <= SAMPLES_MAX.get());
        let end = end.ok_or_else(|| self.shared.halt(SoundError::TooLong { max: SAMPLES_MAX }.into()))?;
        if len == 0 {
            return Ok(());
        }
        if !values.len().is_multiple_of(self.wanted.channels) {
            return Err(self.other("a part of a sample"));
        }
        let hole = at.checked_sub(self.written).ok_or_else(|| self.other("samples that lie before others it gave"))?;
        self.silence(Count::new(hole))?;
        self.push(values)?;
        self.shared.wrote(Count::new(end - self.written));
        self.written = end;
        Ok(())
    }

    /// Writes `values` as the type of the track.
    fn push<T: Value + FeedSample>(&mut self, values: &[T]) -> Result<(), Halted> {
        match self.wanted.stored {
            (from, to) if from == to => self.put(values),
            (Stored::I16, Stored::I32) => self.widen::<T, i16, i32>(values),
            (Stored::I16, Stored::F32) => self.widen::<T, i16, f32>(values),
            (Stored::I16, Stored::F64) => self.widen::<T, i16, f64>(values),
            (Stored::I32, Stored::F64) => self.widen::<T, i32, f64>(values),
            (Stored::F32, Stored::F64) => self.widen::<T, f32, f64>(values),
            (from, to) => unreachable!("whoever begins the import asserts that {to:?} holds {from:?}"),
        }
    }

    /// Writes `values`, which are of type `F`, as `U`.
    fn widen<T: 'static, F: Widen<U> + 'static, U: Value + FeedSample>(&mut self, values: &[T]) -> Result<(), Halted> {
        let own = |value: &T| (value as &dyn Any).downcast_ref::<F>().map(|value| value.to_wide());
        match values.iter().map(own).collect::<Option<Vec<U>>>() {
            Some(wide) => self.put(&wide),
            None => Err(self.other("samples of another type than it had found")),
        }
    }

    fn put<T: FeedSample>(&mut self, values: &[T]) -> Result<(), Halted> {
        let pushed = self.out.push_samples(self.wanted.def.number, values);
        pushed.map_err(|error| self.shared.halt(error.into()))
    }

    /// Writes `samples` of silence.
    fn silence(&mut self, samples: Count<Sample, u64>) -> Result<(), Halted> {
        match self.wanted.stored.1 {
            Stored::I16 => self.zeros::<i16>(samples),
            Stored::I32 => self.zeros::<i32>(samples),
            Stored::F32 => self.zeros::<f32>(samples),
            Stored::F64 => self.zeros::<f64>(samples),
        }
    }

    fn zeros<T: Value + FeedSample>(&mut self, samples: Count<Sample, u64>) -> Result<(), Halted> {
        let channels = self.wanted.channels;
        // whole samples at a time, and at least one of any number of channels
        let most = (SILENCE_MAX / channels).max(1);
        let zeros = vec![T::default(); if samples.get() == 0 { 0 } else { most * channels }];
        let mut left = samples;
        while left.get() > 0 {
            let now = usize::try_from(left.get()).map_or(most, |left| left.min(most));
            self.put(zeros.get(..now * channels).unwrap_or_default())?;
            left -= samples_of(now);
        }
        Ok(())
    }

    pub(super) fn end_track(&mut self, how: &HowOwned) -> Result<(), Halted> {
        let ended = self.out.end(self.wanted.def.number, how);
        ended.map_err(|error| self.shared.halt(error.into()))
    }
}

impl WriteItems for SoundWriter {
    type Error = Halted;

    fn poll_room(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Halted>> {
        let shared = &self.shared;
        self.out.poll_room(cx).map_err(|error| shared.halt(error.into()))
    }

    fn define(&mut self, definition: &DescribeOwned) -> Result<(), Halted> {
        match definition {
            DescribeOwned::Clock(_) => self.define_clock(),
            DescribeOwned::Track(def) => {
                self.check(def.number)?;
                self.define_track()
            }
            // the run carries the app's own already
            DescribeOwned::Bundle { .. } => Ok(()),
            _ => Err(self.other("a definition that no sound has")),
        }
    }

    fn restart(&mut self, _: TrackNum) -> Result<(), Halted> {
        Err(self.other("the sound twice"))
    }

    fn begin_track(&mut self, track: TrackNum, first_item: ItemNum) -> Result<ItemNum, Halted> {
        self.check(track)?;
        self.next = first_item.get();
        Ok(first_item)
    }

    fn push(&mut self, _: TrackNum, _: EventRef<'_>) -> Result<(), Halted> {
        Err(self.other("events in a sound"))
    }

    fn push_levels(&mut self, _: &LevelsBatch) -> Result<(), Halted> {
        Err(self.other("digital signals in a sound"))
    }

    fn start_samples(&mut self, track: TrackNum, grid: SeriesGrid) -> Result<(), Halted> {
        self.check(track)?;
        // a tick of the reader's clock is a sample
        let steps = self.next.checked_sub(grid.grid_index).and_then(|steps| i64::try_from(steps).ok());
        let at = steps.and_then(|steps| grid.grid_tick.checked_add(steps));
        let at = at.and_then(|at| u64::try_from(at).ok());
        self.at = at.ok_or_else(|| self.other("samples before the first of the sound"))?;
        self.begin_samples()
    }

    fn push_flagged<T: FeedSample>(&mut self, track: TrackNum, values: &[T], _: u32) -> Result<(), Halted> {
        self.check(track)?;
        self.take(self.at, values)?;
        let len = samples_of(values.len() / self.wanted.channels).get();
        (self.at, self.next) = (self.at.saturating_add(len), self.next.saturating_add(len));
        Ok(())
    }

    fn gap(&mut self, gap: Gap) -> Result<(), Halted> {
        self.check(gap.track)?;
        self.next = gap.first_item.get().saturating_add(gap.items);
        self.at = self.at.saturating_add(gap.items);
        Ok(())
    }

    fn mark(&mut self, _: TrackNum, _: Tick) -> Result<(), Halted> {
        // nobody sees the run before it is whole
        Ok(())
    }

    fn late(&mut self, _: Late) -> Result<(), Halted> {
        Ok(())
    }

    fn end(&mut self, track: TrackNum, how: &HowOwned) -> Result<(), Halted> {
        self.check(track)?;
        self.end_track(how)
    }
}
