//! The bursts of a series track (TL-15): eventfull's burst detector (its AX-21) run over any series track of the store (a sound,
//! an ADC channel, a current), its result a run of the same store whose events track the timeline draws as a lane of
//! spans, one per burst.
//!
//! [Bursts::begin] registers the result's run with the store and shows it over its track at once; each
//! [Bursts::step] reads what the input holds sealed and writes the bursts it closes, so the caller reports progress
//! and stops between steps. [Bursts::of_run] finds a result again in a project opened later: its run's record names
//! the input and the settings.

use eventfull_bursts::{Error, PRODUCER, Producer, Settings};
use eventfull_core::{ItemsOwned, RunId, TrackId, TrackKindOwned};
use eventfull_store::{HeldRun, RunClosed, RunOptions, Store, describe};
use std::sync::Arc;
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_si::Count;
use ww_si::units::Sample;

pub use eventfull_bursts::{Db, Hysteresis, Settings as BurstsSettings};
pub use eventfull_core::{BURST_PATH, Burst};

/// The crate whose type a bursts track's items are: [Burst] at [BURST_PATH].
pub const BURST_CRATE: &str = "eventfull_core";

/// How far a result got: the input's samples read, of those it holds sealed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BurstsRead {
    /// Samples read: every burst they close is written.
    pub read: Count<Sample, u64>,
    /// Samples the input holds sealed.
    pub sealed: Count<Sample, u64>,
}

impl BurstsRead {
    /// Whether every sealed sample is read.
    pub fn is_done(&self) -> bool {
        self.read.get() >= self.sealed.get()
    }
}

/// A result found in a project: the input it was found in, its settings and its events track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BurstsFound {
    /// The input's run and series track.
    pub input: (RunId, TrackId),
    /// The settings it was found with.
    pub settings: Settings,
    /// Its events track, one span per burst.
    pub track: TrackId,
    /// Bursts it holds.
    pub found: u64,
}

/// The bursts of a series track being found.
pub struct Bursts {
    /// The input's run, held open while it is read.
    held: HeldRun,
    input: TrackId,
    producer: Producer,
    track: TrackId,
}

impl core::fmt::Debug for Bursts {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Bursts")
            .field("input", &self.input)
            .field("run", &self.run())
            .field("track", &self.track)
            .finish_non_exhaustive()
    }
}

impl Bursts {
    /// Begins the bursts of series track `input` of run `input_run` in `store`, found with `settings`, as a run of
    /// `store` written with `options` that shows over its track from now on.
    ///
    /// # Errors
    ///
    /// [Error::Input] for a track that is no series the detector reads, [Error::Settings] for settings it refuses,
    /// [Error::Store] when the store refuses the run.
    pub fn begin(store: &Arc<Store>, (input_run, input): (RunId, TrackId), settings: Settings, options: RunOptions) -> Result<Self, Error> {
        let held = store.read_run(input_run)?;
        let producer = Producer::begin(store, input_run, held.chain_of(input), input, settings, options)?;
        let track = describe::track_def_id(producer.def());
        let bursts = Self { held, input, producer, track };
        store.set_current(bursts.run())?;
        Ok(bursts)
    }

    /// The channels of series track `input` of run `input_run` in `store`: `None` for a track that is no series of
    /// numbers, or one of a grid of cells such as a spectrogram.
    pub fn channels_of(store: &Store, (input_run, input): (RunId, TrackId)) -> Option<u32> {
        let described = store.described(input_run).ok()?;
        let def = described.track_by_id(input)?;
        let TrackKindOwned::Series(series) = &def.kind else { return None };
        let numbers = matches!(def.items, ItemsOwned::Numbers { .. });
        (numbers && series.axes.is_empty()).then_some(series.channels.0)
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

    /// Reads the input's samples sealed since the last step and writes the bursts they close, sealed, so the store's
    /// readers find them.
    ///
    /// # Errors
    ///
    /// [Error] when the input cannot be read or a burst not written.
    pub fn step(&mut self) -> Result<BurstsRead, Error> {
        let progress = self.producer.catch_up(self.held.chain_of(self.input))?;
        self.producer.seal()?;
        Ok(BurstsRead {
            read: Count::new(progress.read),
            sealed: Count::new(progress.sealed),
        })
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
    pub fn of_run(store: &Store, run: RunId) -> Option<BurstsFound> {
        let (input, settings) = Self::input_of(store, run)?;
        let described = store.described(run).ok()?;
        let track = described.tracks.values().next().map(describe::track_def_id)?;
        let held = store.read_run(run).ok()?;
        let found = held.chain_of(track).event_reads(track).ok()?.len();
        Some(BurstsFound { input, settings, track, found })
    }

    /// The input and the settings run `run` of `store` records; `None` for a run of another producer, or a record
    /// this version does not read.
    fn input_of(store: &Store, run: RunId) -> Option<((RunId, TrackId), Settings)> {
        let record = store.run_record(run).ok()?;
        if record.producer.id != PRODUCER {
            return None;
        }
        let settings = Settings::from_ww_bytes_owned(&record.settings?.value).ok()?;
        let read = record.inputs.first()?;
        let identity = read.tracks.first()?;
        Some(((read.run, identity.identity.id()), settings))
    }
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
