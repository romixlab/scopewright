//! The rate of an events track (TL-17): eventfull's rate producer (its AX-23) run over any events track of the store
//! (bursts, decoded frames, edges, log lines), its result a run of the same store whose series track counts the
//! events per window. The run adds its series track with the first window.

use super::follow::{Follow, Followed, Follower};
use eventfull_core::{RunId, TrackId};
use eventfull_rate::{Error, PRODUCER, Producer, Windows, series_def};
use eventfull_store::{ChainReader, PieceSources, RunClosed, RunOptions, Store, describe};
use ww_self::signature::Resolve;
use ww_si::exact_units::Ratio64;

pub use eventfull_rate::{FilterOwned, SettingsOwned as RateSettings};

/// The rate of an events track being counted.
pub type Rate = Follow<Producer>;

impl Follower for Producer {
    type Settings = RateSettings;
    type Error = Error;
    const PRODUCER: &'static str = PRODUCER;
    const NAME: &'static str = "Rate";

    fn begin<P: PieceSources>(
        store: &Store,
        input: (RunId, &ChainReader<P>, TrackId),
        (settings, options): (&RateSettings, RunOptions),
        resolve: Resolve<'_, '_>,
    ) -> Result<Self, Error> {
        Self::begin(store, input, settings, options, resolve)
    }

    fn track(&self) -> TrackId {
        describe::track_def_id(self.def())
    }

    fn run(&self) -> RunId {
        Self::run(self).id()
    }

    fn written(&self) -> u64 {
        Self::written(self)
    }

    fn catch_up_by<P: PieceSources + Sync>(&mut self, reader: &ChainReader<P>, items_max: u64) -> Result<Followed, Error> {
        let progress = Self::catch_up_by(self, reader, items_max)?;
        Ok(Followed::of(progress.read, progress.sealed))
    }

    fn seal(&mut self) -> Result<(), Error> {
        Self::seal(self)
    }

    fn finish(self) -> Result<RunClosed, Error> {
        Self::finish(self)
    }

    fn track_to_come(store: &Store, (run, input): (RunId, (RunId, TrackId)), settings: &RateSettings) -> Option<TrackId> {
        let input_def = store.described(input.0).ok()?.track_by_id(input.1)?.clone();
        let described = store.described(run).ok()?;
        let (&number, clock) = described.clocks.iter().next()?;
        let windows = Windows::new(settings.window, settings.step, clock.ticks_per_second()).ok()?;
        let step = Ratio64::int(windows.step())?;
        Some(describe::track_def_id(&series_def(&input_def, 1, number, (step, settings.instance))))
    }
}
