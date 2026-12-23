//! The bursts of a series track (TL-15): eventfull's burst detector (its AX-21) run over any series track of the store (a sound,
//! an ADC channel, a current), its result a run of the same store whose events track the timeline draws as a lane of
//! spans, one per burst.
//!
//! [Bursts::begin] registers the result's run with the store, and [Bursts::show] shows it over its track, over the span
//! of the timeline it was begun for; each
//! [Bursts::step] reads what the input holds, sealed or not, and writes the bursts it closes, so the caller reports progress
//! and stops between steps. [Bursts::of_run] finds a result again in a project opened later: its run's record names
//! the input and the settings.

use super::{Recorded, edge, recorded};
use eventfull_bursts::{Error, PRODUCER, Producer, Settings};
use eventfull_core::eventfull_time::Ratio64;
use eventfull_core::{ClockSpan, RunId, Tick, TrackId};
use eventfull_store::{HeldRun, RunClosed, RunOptions, Store, StoreError, describe};
use std::sync::Arc;
use ww_si::Count;
use ww_si::units::Sample;

pub use eventfull_bursts::{Hysteresis, Settings as BurstsSettings};
pub use eventfull_core::{BURST_PATH, Burst};

/// The crate whose type a bursts track's items are: [Burst] at [BURST_PATH].
pub const BURST_CRATE: &str = "eventfull_core";

/// How far a result got: the input's samples read, of those it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BurstsRead {
    /// Samples read: every burst they close is written.
    pub read: Count<Sample, u64>,
    /// Samples the input holds, those its writer has not sealed yet included.
    pub held: Count<Sample, u64>,
}

/// The bursts of a series track being found.
pub struct Bursts {
    store: Arc<Store>,
    /// The input's run, held open while it is read.
    held: HeldRun,
    input: TrackId,
    producer: Producer,
    track: TrackId,
    /// The span of the timeline [Self::show] shows it over; `None`: all of it.
    range: Option<ClockSpan>,
    /// Whether it shows over its track.
    shown: bool,
    /// How long before the last sample read a burst not written yet may start; `None` for a rate past 64 bits.
    open_max: Option<Count<Sample, u64>>,
}

impl core::fmt::Debug for Bursts {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        recorded::debug(f, "Bursts", (self.input, self.run(), self.track))
    }
}

impl Bursts {
    /// Begins the bursts of series track `input` of run `input_run` in `store`, found with `settings`, as a run of
    /// `store` written with `options`. [Self::show] shows it over `range` of the timeline, or all of it when `None`.
    ///
    /// # Errors
    ///
    /// [Error::Input] for a track that is no series the detector reads, [Error::Settings] for settings it refuses,
    /// [Error::Store] when the store refuses the run.
    pub fn begin(
        store: &Arc<Store>,
        (input_run, input): (RunId, TrackId),
        (settings, options): (Settings, RunOptions),
        range: Option<ClockSpan>,
    ) -> Result<Self, Error> {
        let held = store.read_run(input_run)?;
        let producer = Producer::begin(store, input_run, held.chain_of(input), input, settings, options)?;
        let track = describe::track_def_id(producer.def());
        let open_max = open_max(&settings, producer.input().rate);
        Ok(Self {
            store: Arc::clone(store),
            held,
            input,
            producer,
            track,
            range,
            shown: false,
            open_max,
        })
    }

    /// Shows the result over its track, over the range it was begun for, however little it holds; one that shows already
    /// stays as it is.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store refuses the put.
    pub fn show(&mut self) -> Result<(), StoreError> {
        if !self.shown {
            super::show(&self.store, (self.run(), self.track), self.range)?;
            self.shown = true;
        }
        Ok(())
    }

    /// The result's run.
    pub fn run(&self) -> RunId {
        self.producer.run().id()
    }

    /// The result's events track.
    pub fn track(&self) -> TrackId {
        self.track
    }

    /// Bursts written so far.
    pub fn found(&self) -> u64 {
        self.producer.written()
    }

    /// Reads the input's samples since the last step, those the writer of a run still written has not sealed yet
    /// included, and writes the bursts they close. Those are sealed: an analysis of the bursts reads sealed events.
    /// The run's live edge moves up to where no burst can start any more.
    ///
    /// # Errors
    ///
    /// [Error] when the input cannot be read or a burst not written.
    pub fn step(&mut self) -> Result<BurstsRead, Error> {
        if let Some(error) = self.store.refresh_held(&mut self.held).failed {
            return Err(error.into());
        }
        let before = self.producer.written();
        let progress = self.producer.catch_up(self.held.chain_of(self.input))?;
        let read = BurstsRead {
            read: Count::new(progress.read),
            held: Count::new(progress.sealed),
        };
        self.cover_read(read)?;
        if self.producer.written() != before {
            self.producer.seal()?;
            self.cover_written()?;
        }
        Ok(read)
    }

    /// Says the result is complete up to where the longest burst still open could start, once `read` is read.
    fn cover_read(&self, read: BurstsRead) -> Result<(), StoreError> {
        let Some(open_max) = self.open_max else { return Ok(()) };
        if let Some(edge) = edge::sample_before(self.held.chain_of(self.input), self.input, (read.read, open_max))? {
            self.producer.run().cover_to(&self.producer.input().clock, edge);
        }
        Ok(())
    }

    /// Says the result is complete up to the end of the last burst written: the next one starts at it or later.
    fn cover_written(&self) -> Result<(), StoreError> {
        let written = self.store.read_run(self.run())?;
        let end = written.chain_of(self.track).sealed_end(self.track)?.latest_end;
        if let Some(edge) = end.and_then(|end| end.checked_sub(1)) {
            self.producer.run().cover_to(&self.producer.input().clock, Tick(edge));
        }
        Ok(())
    }

    /// Writes what is still open, cut, and closes the result's run: what is written is the whole result. A result
    /// stopped early closes so too; the caller drops its run where it is not wanted.
    ///
    /// # Errors
    ///
    /// [Error] when a burst is not written or the run does not close.
    pub fn finish(self) -> Result<RunClosed, Error> {
        self.producer.finish()
    }

    /// The result that run `run` of `store` holds; `None` for a run of another producer, or one whose record names no
    /// series input or settings this version reads.
    pub fn of_run(store: &Store, run: RunId) -> Option<Recorded<Settings>> {
        let (input, settings) = recorded::input_of::<Settings>(store, run, PRODUCER)?;
        let described = store.described(run).ok()?;
        let track = described.tracks.values().next().map(describe::track_def_id)?;
        let held = store.read_run(run).ok()?;
        let found = held.chain_of(track).event_reads(track).ok()?.len();
        Some(Recorded { input, settings, track, written: found })
    }
}

/// How many samples at `rate` a burst found with `settings` may start before the last sample read, and not be written:
/// the longest burst, and the half frame of its spectrum after its end. `None` for a rate past 64 bits.
fn open_max(settings: &Settings, rate: Ratio64) -> Option<Count<Sample, u64>> {
    let longest = Ratio64::new(u64::from(settings.longest.get()), 1_000_000)?;
    let (samples, over) = longest.checked_mul(rate)?.parts();
    samples.div_ceil(over).checked_add(u64::from(settings.fft / 2)).map(Count::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bursts_track_names_its_items_by_the_burst_crate_and_path() {
        let named = eventfull_core::type_ref_owned(BURST_PATH);
        assert_eq!((named.krate.crate_id.as_str(), named.path.as_str()), (BURST_CRATE, "Burst"));
    }
}
