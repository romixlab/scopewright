//! The samples of a burst, read from the series it was found in.

use super::Error;
use super::measured::Found;
use core::ops::Range;
use eventfull_core::{RunId, Tick, TickSpan, TrackId};
use eventfull_follow::{SeriesInput, ValueBufs, pairs, within};
use eventfull_store::{HeldRun, Store, StoreError};
use ww_si::Count;
use ww_si::exact_units::units::Sample;
use ww_tape::SeriesTimeline;

/// The most quiet samples before a burst that its level is read from.
const QUIET_MAX: u64 = 4096;
/// A short burst takes this many.
const QUIET_MIN: u64 = 64;
/// Most samples of one burst that are read.
const BURST_SAMPLES_MAX: Count<Sample, u64> = Count::new(1 << 22);

/// The series that bursts were found in, one channel of it.
pub(super) struct Signal {
    held: HeldRun,
    input: SeriesInput,
    bufs: ValueBufs,
    /// The tick of its last sealed sample.
    last: Option<i64>,
}

/// What a series says of time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rates {
    /// Seconds from a sample to the next.
    pub(super) sample: f64,
    /// Seconds a tick.
    pub(super) tick: f64,
}

/// The samples of a burst.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Samples {
    /// Every one of them, and the quiet ones right before it.
    Read { quiet: Vec<f64>, burst: Vec<f64> },
    /// They are not there, or not all.
    Missing,
    /// There are more than [BURST_SAMPLES_MAX].
    Long,
}

impl Samples {
    /// How many were read.
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Read { quiet, burst } => quiet.len() + burst.len(),
            Self::Missing | Self::Long => 0,
        }
    }
}

impl Signal {
    /// Channel `channel` of series `track` of run `run` of `store`.
    pub(super) fn open(store: &Store, (run, track): (RunId, TrackId), channel: u32) -> Result<Self, Error> {
        let held = store.read_run(run)?;
        let input = SeriesInput::of(held.chain_of(track), track, channel).map_err(Error::Input)?;
        Ok(Self { held, input, bufs: ValueBufs::default(), last: None })
    }

    /// Reads on what the writer of the series sealed since.
    pub(super) fn refresh(&mut self) -> Result<(), StoreError> {
        let track = self.input.track;
        // a run read through its guard is borrowed once for both chains
        let run = &mut *self.held;
        let chain = match run.streams.get_mut(&track) {
            Some(chain) => chain,
            None => &mut run.events,
        };
        chain.refresh()?;
        self.last = chain.sealed_end(track)?.last_tick;
        Ok(())
    }

    /// Whether every sample before `end` is sealed.
    pub(super) fn is_sealed(&self, end: Tick) -> bool {
        // a burst ends one tick past its last sample
        self.last.is_some_and(|last| end.0 <= last.saturating_add(1))
    }

    pub(super) fn timeline(&self) -> Result<SeriesTimeline, StoreError> {
        Ok(self.held.chain_of(self.input.track).series_timeline(self.input.track)?.0)
    }

    /// How long its samples and the ticks of its clock are.
    pub(super) fn rates(&self) -> Rates {
        let (samples, over) = self.input.rate.parts();
        let sample = over as f64 / samples as f64;
        let (ticks, over) = self.input.period.parts();
        Rates { sample, tick: sample * over as f64 / ticks as f64 }
    }

    /// The samples of the burst `found`, and the quiet ones since the burst before it, as far as its level needs them.
    pub(super) fn read(&mut self, timeline: &SeriesTimeline, found: &Found) -> Result<Samples, StoreError> {
        let Some((quiet, burst)) = places(timeline, found) else {
            return Ok(Samples::Missing);
        };
        if burst.end - burst.start > BURST_SAMPLES_MAX.get() {
            return Ok(Samples::Long);
        }
        let mut next = quiet.start;
        let mut is_whole = true;
        let mut values: Vec<f64> = Vec::new();
        let (parts, is_complex) = (self.input.parts(), self.input.complex);
        let chain = self.held.chain_of(self.input.track);
        self.input.visit(chain, quiet.start..burst.end, &mut self.bufs, |first, read| {
            if first != next {
                // samples lost: what lies before them is no quiet right before the burst
                values.clear();
                is_whole &= first <= burst.start;
            }
            next = first + (read.len() / parts) as u64;
            if is_complex {
                let magnitude = |re: f32, im: f32| (f64::from(re) * f64::from(re) + f64::from(im) * f64::from(im)).sqrt();
                values.extend(pairs(read).map(|value| magnitude(value.re, value.im)));
            } else {
                values.extend(read.iter().copied().map(f64::from));
            }
        })?;
        let samples = usize::try_from(burst.end - burst.start).unwrap_or(usize::MAX);
        let quiet = values.len().checked_sub(samples).filter(|_| is_whole && next == burst.end);
        Ok(quiet.map_or(Samples::Missing, |quiet| {
            let burst = values.split_off(quiet);
            Samples::Read { quiet: values, burst }
        }))
    }
}

/// The places of the quiet samples before the burst `found` and of its own, all in one stretch of the series; None where
/// no stretch holds one.
fn places(timeline: &SeriesTimeline, found: &Found) -> Option<(Range<u64>, Range<u64>)> {
    let span = TickSpan::new(found.start, found.end)?;
    let (stretch, (from, to)) = timeline
        .stretches()
        .iter()
        .map(|stretch| (stretch, within(stretch, timeline.period(), Some(span))))
        .find(|(_, (from, to))| from < to)?;
    let since = found.before.and_then(|before| TickSpan::new(before.min(found.start), found.start));
    let free = since.map_or(stretch.first_item.get(), |since| within(stretch, timeline.period(), Some(since)).0);
    let quiet = (to - from).clamp(QUIET_MIN, QUIET_MAX);
    Some((from.saturating_sub(quiet).max(free).min(from)..from, from..to))
}
