//! The rate of an events track (TL-17): eventfull's rate producer (its AX-23) run over any events track of the store
//! (bursts, decoded frames, edges, log lines), its result a run of the same store whose series track counts the
//! events per window.
//!
//! [Rate::begin] registers the result's run with the store; the run adds its series track with the first window, and
//! shows over it from then on. Each [Rate::step] reads what the input holds sealed and writes the windows it closes,
//! so the caller reports progress and stops between steps. [Rate::of_run] finds a result again in a project opened later: its run's record names the input and
//! the settings.

use eventfull_core::{RunId, TrackId, TrackKindOwned};
use eventfull_rate::{Error, PRODUCER, Producer, Windows, series_def};
use eventfull_store::{HeldRun, RunClosed, RunOptions, Store, describe};
use std::sync::Arc;
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_self::signature::Resolve;
use ww_si::Count;
use ww_si::exact_units::Ratio64;
use ww_si::units::Event;

pub use eventfull_rate::{FilterOwned as RateFilter, SettingsOwned as RateSettings};

/// Input events one step reads at most, so a job reports progress and stops between steps.
const STEP_EVENTS_MAX: u64 = 1 << 18;

/// How far a result got: the input's events read, of those it holds sealed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateRead {
    /// Events read: every window they close is written.
    pub read: Count<Event, u64>,
    /// Events the input holds sealed.
    pub sealed: Count<Event, u64>,
}

/// A result found in a project: the input it counts, its settings and its series track.
#[derive(Clone, Debug, PartialEq)]
pub struct RateFound {
    /// The input's run and events track.
    pub input: (RunId, TrackId),
    /// The settings it was counted with.
    pub settings: RateSettings,
    /// Its series track, a count per window.
    pub track: TrackId,
    /// Windows it holds.
    pub windows: u64,
}

/// The rate of an events track being counted.
pub struct Rate {
    store: Arc<Store>,
    /// The input's run, held open while it is read.
    held: HeldRun,
    input: TrackId,
    producer: Producer,
    track: TrackId,
    /// Whether the run shows over its track: from the first window on.
    shown: bool,
}

impl core::fmt::Debug for Rate {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Rate")
            .field("input", &self.input)
            .field("run", &self.run())
            .field("track", &self.track)
            .finish_non_exhaustive()
    }
}

impl Rate {
    /// Begins the rate of events track `input` of run `input_run` in `store`, counted with `settings`, as a run of
    /// `store` written with `options` that shows over its track once it adds it. `resolve` finds the API snapshots a
    /// filter's field needs that the items' bundle leaves out: a quantity's `Fixed`, such as a burst's peak.
    ///
    /// # Errors
    ///
    /// [Error::Input] for a track that is no events track, [Error::Settings] for settings it refuses, [Error::Field]
    /// for a filter's field the items do not have, [Error::Store] when the store refuses the run.
    pub fn begin(
        store: &Arc<Store>,
        (input_run, input): (RunId, TrackId),
        settings: &RateSettings,
        options: RunOptions,
        resolve: Resolve<'_, '_>,
    ) -> Result<Self, Error> {
        let held = store.read_run(input_run)?;
        let producer = Producer::begin(store, (input_run, held.chain_of(input), input), settings, options, resolve)?;
        let track = describe::track_def_id(producer.def());
        Ok(Self {
            store: Arc::clone(store),
            held,
            input,
            producer,
            track,
            shown: false,
        })
    }

    /// Whether the rate reads track `input` of run `input_run` in `store`: an events track whose items keep their
    /// order, no state track.
    pub fn reads(store: &Store, (input_run, input): (RunId, TrackId)) -> bool {
        let Ok(described) = store.described(input_run) else { return false };
        described
            .track_by_id(input)
            .is_some_and(|def| matches!(def.kind, TrackKindOwned::Events(_)) && def.repeat.state().is_none())
    }

    /// The result's run.
    pub fn run(&self) -> RunId {
        self.producer.run().id()
    }

    /// The result's series track: the store holds it once the first window is written.
    pub fn track(&self) -> TrackId {
        self.track
    }

    /// Windows written so far.
    pub fn windows(&self) -> u64 {
        self.producer.written()
    }

    /// Reads at most [STEP_EVENTS_MAX] of the input's events sealed since the last step and writes the windows they
    /// close, sealed, so the store's readers find them.
    ///
    /// # Errors
    ///
    /// [Error] when the input cannot be read or a window not written.
    pub fn step(&mut self) -> Result<RateRead, Error> {
        let progress = self.producer.catch_up_by(self.held.chain_of(self.input), STEP_EVENTS_MAX)?;
        self.producer.seal()?;
        if !self.shown && self.producer.track().is_some() {
            self.store.set_current(self.run())?;
            self.shown = true;
        }
        Ok(RateRead {
            read: Count::new(progress.read),
            sealed: Count::new(progress.sealed),
        })
    }

    /// Writes the windows still open and closes the result's run, shown over its track if it has one: what is
    /// written is the whole result, the windows it holds. A result stopped early closes so too; the caller drops its
    /// run where it is not wanted.
    ///
    /// # Errors
    ///
    /// [Error] when a window is not written or the run does not close.
    pub fn finish(self) -> Result<(RunClosed, u64), Error> {
        let (run, track) = (self.run(), self.track);
        let closed = self.producer.finish()?;
        let windows = Self::windows_of(&self.store, run, track)?;
        if !self.shown && windows > 0 {
            self.store.set_current(run)?;
        }
        Ok((closed, windows))
    }

    /// The windows track `track` of run `run` of `store` holds: none before the first is written.
    fn windows_of(store: &Store, run: RunId, track: TrackId) -> Result<u64, Error> {
        if store.described(run)?.track_by_id(track).is_none() {
            return Ok(0);
        }
        Ok(store.read_run(run)?.chain_of(track).sealed_end(track)?.items)
    }

    /// The result that run `run` of `store` holds; `None` for a run of another producer, or one whose record names no
    /// events input or settings this version reads.
    pub fn of_run(store: &Store, run: RunId) -> Option<RateFound> {
        let (input, settings) = Self::input_of(store, run)?;
        let described = store.described(run).ok()?;
        let Some(track) = described.tracks.values().next().map(describe::track_def_id) else {
            let track = Self::track_to_come(store, (run, input), &settings)?;
            return Some(RateFound { input, settings, track, windows: 0 });
        };
        let windows = Self::windows_of(store, run, track).ok()?;
        Some(RateFound { input, settings, track, windows })
    }

    /// The series track run `run` of `store` adds with its first window, the rate of `input` counted with `settings`:
    /// a result with no window written yet.
    fn track_to_come(store: &Store, (run, input): (RunId, (RunId, TrackId)), settings: &RateSettings) -> Option<TrackId> {
        let input_def = store.described(input.0).ok()?.track_by_id(input.1)?.clone();
        let described = store.described(run).ok()?;
        let (&number, clock) = described.clocks.iter().next()?;
        let windows = Windows::new(settings.window, settings.step, clock.ticks_per_second()).ok()?;
        let step = Ratio64::int(windows.step())?;
        Some(describe::track_def_id(&series_def(&input_def, 1, number, step)))
    }

    /// The input and the settings run `run` of `store` records; `None` for a run of another producer, or a record
    /// this version does not read.
    fn input_of(store: &Store, run: RunId) -> Option<((RunId, TrackId), RateSettings)> {
        let record = store.run_record(run).ok()?;
        if record.producer.id != PRODUCER {
            return None;
        }
        let settings = RateSettings::from_ww_bytes_owned(&record.settings?.value).ok()?;
        let read = record.inputs.first()?;
        let identity = read.tracks.first()?;
        Some(((read.run, identity.identity.id()), settings))
    }
}
