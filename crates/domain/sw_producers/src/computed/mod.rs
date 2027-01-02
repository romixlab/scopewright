//! Series computed of others (TL-283): the sum, the difference, the product or the ratio of two tracks, and a track
//! scaled, made positive, derived or integrated, as a run of its own whose series holds 64-bit floats.
//!
//! A second track is read at the times of the first, straight between its samples. Where it has a gap or does not reach,
//! the result has a gap, and so has a ratio by zero. An integral and a derivative start anew after a gap. Several
//! channels are computed one by one; a track of one channel goes with each.
//!
//! [Computed] is used as [Operator](crate::operator::Operator) is: a run still written is followed as it grows, as far as
//! both tracks reach. Units are the caller's: it gives the result's, and the gains that bring the values to it.

mod maths;
mod output;
mod second;

use crate::Recorded;
use crate::operator::{OperatorRead, recorded_series};
use crate::recorded;
use crate::shown::Shown;
use eventfull_core::{ClockSpan, RunId, Tick, TickSpan, TrackId};
use eventfull_series_op::{InputError, SettingsError, Source};
use eventfull_store::{HeldRun, NumberBufs, RunClosed, RunOptions, Store, StoreError, zero_of};
use maths::Maths;
use output::{Batch, Output};
use second::{Second, channels};
use std::sync::Arc;
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::exact_units::Ratio64;
use ww_si::units::Sample;
use ww_tape::samples::Scalar;
use ww_tape::{ItemNum, SeriesStretch, SeriesTimeline, TypeRefOwned};

pub use eventfull_series_op::Error;

/// The id of the producer in its runs' records.
pub const PRODUCER: &str = "scopewright_operator";

/// Samples of the first input one read takes at most, and about those of the second around them.
const READ_SAMPLES: Count<Sample, u64> = Count::new(1 << 16);
/// Samples of the first input one step takes at most, so that a job reports progress and stops between steps.
const STEP_SAMPLES: Count<Sample, u64> = Count::new(1 << 20);

/// What a computed series' samples are made of.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq), ww_repr = u4)]
pub enum Op {
    /// The first track and the second.
    Sum,
    /// The first track less the second.
    Difference,
    /// The first track times the second.
    Product,
    /// The first track by the second.
    Ratio,
    /// The track times `factor`, and `offset` more.
    Scale {
        /// What each value is multiplied by.
        factor: f64,
        /// What is added after, in the track's unit.
        offset: f64,
    },
    /// The track's values without their sign.
    Absolute,
    /// The change from one sample to the next, per second.
    Derivative,
    /// The area under the track from the first sample after each gap, in seconds.
    Integral,
}

impl Op {
    /// Whether it takes a second track.
    #[must_use]
    pub const fn takes_second(self) -> bool {
        matches!(self, Self::Sum | Self::Difference | Self::Product | Self::Ratio)
    }

    /// Its name, which tells its results over one input apart.
    const fn name(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Difference => "difference",
            Self::Product => "product",
            Self::Ratio => "ratio",
            Self::Scale { .. } => "scale",
            Self::Absolute => "absolute",
            Self::Derivative => "derivative",
            Self::Integral => "integral",
            Self::Unknown(_) => "unknown",
        }
    }

    fn is_finite(self) -> bool {
        match self {
            Self::Scale { factor, offset } => factor.is_finite() && offset.is_finite(),
            _ => true,
        }
    }
}

/// The second track of an operator of two, and the run of it that is read.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Other {
    /// The run.
    pub run: RunId,
    /// The track.
    pub track: TrackId,
}

/// What brings values of one unit to another.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct Gains {
    /// What the second track's values are multiplied by first: 0.001 for mV beside V.
    pub second: f64,
    /// What the result is multiplied by last: 0.001 for mV times A in W.
    pub result: f64,
}

impl Default for Gains {
    fn default() -> Self {
        Self { second: 1.0, result: 1.0 }
    }
}

/// The settings of one computed series, as its run keeps them.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Settings<'i> {
    /// What its samples are made of.
    pub op: Op,
    /// The second track; None for an operator of one.
    pub second: Option<Other>,
    /// What brings the values to the result's unit.
    pub gains: Gains,
    /// The stretch of the inputs read, on their clock: samples of the first outside it are left out. None: all of them.
    pub span: Option<TickSpan>,
    /// Which of several results over one input this is.
    pub instance: u32,
    /// The result track's label, its lane's title. None: the input's label and the operator's name.
    pub label: Option<&'i str>,
}

impl SettingsOwned {
    /// Refused when a field is out of its range.
    fn check(&self) -> Result<(), SettingsError> {
        let is_right = self.op.is_finite() && self.gains.second.is_finite() && self.gains.result.is_finite();
        if matches!(self.op, Op::Unknown(_)) || !is_right || self.op.takes_second() != self.second.is_some() {
            return Err(SettingsError::Op);
        }
        if self.span.is_some_and(|span| span.start() >= span.end()) {
            return Err(SettingsError::Span);
        }
        if self.label.as_deref().is_some_and(|label| !eventfull_follow::label_in_range(label)) {
            return Err(SettingsError::Label);
        }
        Ok(())
    }
}

/// The label of the result of `settings` over the track labelled `input`.
fn label(settings: &SettingsOwned, input: &str) -> String {
    settings.label.clone().unwrap_or_else(|| format!("{input} {}", settings.op.name()))
}

/// The value of a stored `number`, where `zero` stands for 0 and each step is worth `scale`.
fn scaled(number: f64, zero: f64, scale: f64) -> f64 {
    (number - zero) * scale
}

/// A computed series being written.
pub struct Computed {
    store: Arc<Store>,
    /// The first input's run, held open while it is read.
    held: HeldRun,
    source: Source,
    second: Option<Second>,
    span: Option<TickSpan>,
    /// The first input's next sample to read.
    next: u64,
    bufs: NumberBufs,
    batch: Batch,
    output: Output,
    shown: Shown,
}

impl core::fmt::Debug for Computed {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        recorded::debug(f, "Computed", (self.source.track, self.run(), self.track()))
    }
}

/// Whether the samples of `source` are single real numbers, as an operator takes them.
fn real(source: Source) -> Result<Source, Error> {
    if source.element.scalar() == Scalar::Bool {
        return Err(Error::Input(InputError::SampleType));
    }
    if source.element.parts.0 != 1 {
        return Err(Error::Input(InputError::Parts));
    }
    Ok(source)
}

/// `second`, where it goes with `first`: on its clock, and of as many channels, unless either has one.
fn beside(first: &Source, second: Source) -> Result<Source, Error> {
    if second.clock.key() != first.clock.key() {
        return Err(Error::Input(InputError::Clock));
    }
    if first.channels != second.channels && first.channels != 1 && second.channels != 1 {
        return Err(Error::Input(InputError::Channel));
    }
    Ok(second)
}

/// The second track `other` of `store` at work beside `first`; a unit that the result takes over from it goes into
/// `options`.
fn opened(store: &Arc<Store>, first: &Source, Other { run, track }: Other, options: &mut RunOptions) -> Result<Second, Error> {
    let held = store.read_run(run)?;
    let reader = held.chain_of(track);
    let other = beside(first, real(Source::of(reader, track).map_err(Error::Input)?)?)?;
    eventfull_follow::carry(&other.def, &reader.described().bundles, options);
    Ok(Second::of(store, run, other, held))
}

/// From a sample of `source` to the next, in seconds; 1 on a clock that counts no time, for an operator that needs none.
fn step_of(source: &Source, op: Op) -> Result<f64, Error> {
    match source.clock.ticks_per_second() {
        Some(per_second) => Ok(float(source.period) / float(per_second)),
        None if matches!(op, Op::Derivative | Op::Integral) => Err(Error::Input(InputError::Places)),
        None => Ok(1.0),
    }
}

/// `ratio` as the nearest float.
#[expect(clippy::cast_precision_loss, reason = "a rate to 53 bits")]
fn float(ratio: Ratio64) -> f64 {
    let (numerator, denominator) = ratio.parts();
    numerator as f64 / denominator as f64
}

impl Computed {
    /// Begins the operator `settings` name over series track `input` of run `input_run` in `store`, as a run of `store`
    /// written with `options` whose values are in `unit`. [Self::show] shows it over `range` of the timeline, or all of it
    /// when `None`.
    ///
    /// # Errors
    ///
    /// [Error::Input] for a track the operator does not read or a second that does not go with the first,
    /// [Error::Settings] for settings it refuses, [Error::Store] when the store refuses the run.
    pub fn begin(
        store: &Arc<Store>,
        (input_run, input): (RunId, TrackId),
        ((settings, unit), mut options): ((&SettingsOwned, Option<TypeRefOwned>), RunOptions),
        range: Option<ClockSpan>,
    ) -> Result<Self, Error> {
        settings.check().map_err(Error::Settings)?;
        let held = store.read_run(input_run)?;
        let reader = held.chain_of(input);
        let source = real(Source::of(reader, input).map_err(Error::Input)?)?;
        // a unit that the result takes over is defined in its input's run
        eventfull_follow::carry(&source.def, &reader.described().bundles, &mut options);
        let second = settings.second.map(|other| opened(store, &source, other, &mut options)).transpose()?;
        let wide = channels(&source).max(second.as_ref().map_or(1, |second| channels(&second.source)));
        let maths = Maths::new((settings.op, settings.gains), step_of(&source, settings.op)?, wide);
        let inputs = ((input_run, &source), second.as_ref().map(|second| (second.run, &second.source)));
        let output = Output::begin(store, inputs, (settings, unit), options, maths)?;
        Ok(Self {
            store: Arc::clone(store),
            held,
            source,
            second,
            span: settings.span,
            next: 0,
            bufs: NumberBufs::default(),
            batch: Batch::default(),
            output,
            shown: Shown::new(range),
        })
    }

    /// The result's run.
    pub fn run(&self) -> RunId {
        self.output.run()
    }

    /// The result's series track.
    pub fn track(&self) -> TrackId {
        self.output.track()
    }

    /// The second track it reads, and its run; `None` for an operator of one.
    pub fn second(&self) -> Option<(RunId, TrackId)> {
        self.second.as_ref().map(|second| (second.run, second.source.track))
    }

    /// Samples written so far.
    pub fn written(&self) -> Count<Sample, u64> {
        Count::new(self.output.written())
    }

    /// Reads samples of the inputs from where the last step stopped, those their writers added meanwhile included, and
    /// writes what they make. It reads as far as both tracks reach while the second is still written, and at most
    /// a fixed number of samples, so the caller steps again while fewer are read than held.
    ///
    /// # Errors
    ///
    /// [Error] when an input cannot be read or a sample not written.
    pub fn step(&mut self) -> Result<OperatorRead, Error> {
        self.refresh()?;
        let track = self.source.track;
        let held = self.held.chain_of(track).sealed_end(track)?.items;
        let settled = self.second.as_ref().map(Second::settled).transpose()?.flatten();
        let (timeline, _damage) = self.held.chain_of(track).series_timeline(track)?;
        let most = held.min(self.next.saturating_add(STEP_SAMPLES.get()));
        while self.next < most {
            match self.place(&timeline, settled) {
                Place::At(stretch, end) => self.take(&timeline, &stretch, end.min(most))?,
                Place::Skip(to) => self.next = to.min(held),
                Place::None => break,
            }
        }
        Ok(OperatorRead { read: Count::new(self.next), held: Count::new(held) })
    }

    /// Takes in what the writers of both inputs added since the last step.
    fn refresh(&mut self) -> Result<(), Error> {
        if let Some(second) = &mut self.second {
            second.refresh(&self.store)?;
        }
        self.store.refresh_held(&mut self.held).failed.map_or(Ok(()), |error| Err(error.into()))
    }

    /// Where the next sample lies, and how far one read goes from there: to the tick `settled` while the second grows.
    fn place(&self, timeline: &SeriesTimeline, settled: Option<i64>) -> Place {
        let Some(stretch) = timeline.stretch_of(ItemNum::new(self.next)).copied() else {
            // samples the input lost: on at its next stretch
            let after = timeline.stretches().iter().find(|stretch| stretch.first_item.get() > self.next);
            return after.map_or(Place::None, |stretch| Place::Skip(stretch.first_item.get()));
        };
        let (from, to) = eventfull_follow::within(&stretch, timeline.period(), self.span);
        if self.next < from && from < to {
            return Place::Skip(from);
        }
        if self.next < from || self.next >= to {
            return Place::Skip(stretch.end_item.get());
        }
        let settled = settled.map_or(u64::MAX, |tick| {
            let until = TickSpan::new(Tick(i64::MIN), Tick(tick.saturating_add(1)));
            eventfull_follow::within(&stretch, timeline.period(), until).1
        });
        let end = to.min(settled).min(self.next.saturating_add(self.read_samples().get()));
        if end <= self.next { Place::None } else { Place::At(stretch, end) }
    }

    /// Samples of the first input one read takes: fewer where the second has more in the same time.
    fn read_samples(&self) -> Count<Sample, u64> {
        let Some(second) = &self.second else { return READ_SAMPLES };
        let ((n, d), (second_n, second_d)) = (self.source.period.parts(), second.source.period.parts());
        let [n, d, second_n, second_d] = [n, d, second_n, second_d].map(u128::from);
        let samples = (u128::from(READ_SAMPLES.get()) * n).saturating_mul(second_d) / d.saturating_mul(second_n).max(1);
        let most = READ_SAMPLES.get();
        Count::new(u64::try_from(samples).unwrap_or(most).clamp(1, most))
    }

    /// Reads the samples of `stretch` from the next one to `end`, and writes what they make.
    fn take(&mut self, timeline: &SeriesTimeline, stretch: &SeriesStretch, end: u64) -> Result<(), Error> {
        let track = self.source.track;
        let (zero, scale, width) = (zero_of(&self.source.element), stretch.grid.scale.to_f64(), channels(&self.source).max(1));
        let batch = &mut self.batch;
        batch.clear();
        let mut take = |first: u64, numbers: &[f64]| {
            batch.items.extend((first..).take(numbers.len() / width).map(ItemNum::new));
            batch.first.extend(numbers.iter().map(|number| scaled(*number, zero, scale)));
        };
        self.held.chain_of(track).visit_numbers(track, self.next..end, &mut self.bufs, &mut take)?;
        for &sample in &self.batch.items {
            let tick = stretch.grid.tick(timeline.period(), sample).ok_or(Error::Tick { sample: sample.get() })?;
            self.batch.ticks.push(Tick(tick));
        }
        if let Some(second) = &mut self.second {
            second.at(&self.batch.ticks, &mut self.batch.second)?;
        }
        self.output.write(&self.batch, stretch.grid)?;
        self.next = end;
        Ok(())
    }

    /// Shows the result over its track, over the range it was begun for; one that shows already stays as it is.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store refuses the put.
    pub fn show(&mut self) -> Result<(), StoreError> {
        let result = (self.run(), self.track());
        self.shown.show(&self.store, result)
    }

    /// Shows the result over `ranges` of the timeline alone, in place of where it shows now; none leaves it as it is.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store refuses a put.
    pub fn show_over(&mut self, ranges: &[ClockSpan]) -> Result<(), StoreError> {
        let result = (self.run(), self.track());
        self.shown.show_over(&self.store, result, ranges)
    }

    /// Closes the result's run: what is written is the whole result.
    ///
    /// # Errors
    ///
    /// [Error] when the rest is not written or the run does not close.
    pub fn finish(self) -> Result<RunClosed, Error> {
        self.output.finish()
    }

    /// The result that run `run` of `store` holds; `None` for a run of another producer, or one whose record this version
    /// does not read.
    pub fn of_run(store: &Store, run: RunId) -> Option<Recorded<SettingsOwned>> {
        recorded_series(store, run, PRODUCER)
    }
}

/// Where the first input's next sample lies.
enum Place {
    /// On this stretch: samples up to the number given are read at once.
    At(SeriesStretch, u64),
    /// Nowhere that is read: on at the sample given.
    Skip(u64),
    /// Nowhere yet.
    None,
}
