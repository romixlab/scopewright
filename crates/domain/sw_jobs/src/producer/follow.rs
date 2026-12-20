//! What the analyses that follow an events track share (rate, filter, histogram): an eventfull producer run over an
//! events track of the store, its result a run of the same store shown over its track.
//!
//! [Follow::begin] registers the result's run with the store; the run shows over its track once the track holds an
//! item, over the span of the timeline it was begun for. Each [Follow::step] reads what the input holds sealed and
//! writes what it makes of it, so the caller reports progress and stops between steps. [Follow::of_run] finds a result
//! again in a project opened later: its run's record names the input and the settings.

use super::{Recorded, recorded};
use eventfull_core::{ClockSpan, RunId, TrackId, TrackKindOwned};
use eventfull_store::{ChainReader, HeldRun, PieceSources, RunClosed, RunOptions, Store, StoreError, describe};
use std::sync::Arc;
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_self::signature::Resolve;
use ww_si::Count;
use ww_si::units::Event;

/// Input events one step reads at most, so a job reports progress and stops between steps.
const STEP_EVENTS_MAX: u64 = 1 << 18;

/// An eventfull producer that follows an events track: what [Follow] calls of it.
pub trait Follower: Sized {
    /// The settings a run's record keeps.
    type Settings: DeserializeShrinkWrapOwned;
    /// Why it is refused or stopped.
    type Error: From<StoreError>;
    /// The id of the producer in its runs' records.
    const PRODUCER: &'static str;
    /// Its name in a result's debug print.
    const NAME: &'static str;

    /// Begins it over `input`, an events track of a run read through a reader, as a run of `store` written with
    /// `settings` and options.
    ///
    /// # Errors
    ///
    /// The producer's when it refuses the input or the settings, or the store the run.
    fn begin<P: PieceSources>(
        store: &Store,
        input: (RunId, &ChainReader<P>, TrackId),
        settings: (&Self::Settings, RunOptions),
        resolve: Resolve<'_, '_>,
    ) -> Result<Self, Self::Error>;

    /// Its result's track.
    fn track(&self) -> TrackId;

    /// Its result's run.
    fn run(&self) -> RunId;

    /// Items written so far: windows, events.
    fn written(&self) -> u64;

    /// Reads at most `items_max` of the input's items sealed since the last call and writes what they make.
    ///
    /// # Errors
    ///
    /// The producer's when the input cannot be read or an item not written.
    fn catch_up_by<P: PieceSources + Sync>(&mut self, reader: &ChainReader<P>, items_max: u64) -> Result<Followed, Self::Error>;

    /// Seals what it wrote.
    ///
    /// # Errors
    ///
    /// The store's when the seal is refused.
    fn seal(&mut self) -> Result<(), Self::Error>;

    /// Writes what is left and closes its run.
    ///
    /// # Errors
    ///
    /// The producer's when an item is not written or the run does not close.
    fn finish(self) -> Result<RunClosed, Self::Error>;

    /// The track a result run with no item written adds with its first, of `at`: the run and its input's run and
    /// track, read with `settings`; `None` where the store cannot tell.
    fn track_to_come(store: &Store, at: (RunId, (RunId, TrackId)), settings: &Self::Settings) -> Option<TrackId>;
}

/// How far a result got: the input's events read, of those it holds sealed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Followed {
    /// Events read: everything they make is written.
    pub read: Count<Event, u64>,
    /// Events the input holds sealed.
    pub sealed: Count<Event, u64>,
}

impl Followed {
    /// `read` of the `sealed` events of the input.
    pub fn of(read: u64, sealed: u64) -> Self {
        Self { read: Count::new(read), sealed: Count::new(sealed) }
    }
}

/// A result being made by producer `F` over an events track.
pub struct Follow<F> {
    store: Arc<Store>,
    /// The input's run, held open while it is read.
    held: HeldRun,
    input: TrackId,
    producer: F,
    track: TrackId,
    /// The span of the timeline the run shows over; `None`: all of it.
    range: Option<ClockSpan>,
    /// Whether the run shows over its track: from the first item on.
    shown: bool,
}

impl<F: Follower> core::fmt::Debug for Follow<F> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        recorded::debug(f, F::NAME, (self.input, self.run(), self.track))
    }
}

/// Whether the analyses that follow an events track read track `input` of run `input_run` in `store`: an events track
/// whose items keep their order, no state track.
pub fn follows(store: &Store, (input_run, input): (RunId, TrackId)) -> bool {
    let Ok(described) = store.described(input_run) else { return false };
    described
        .track_by_id(input)
        .is_some_and(|def| matches!(def.kind, TrackKindOwned::Events(_)) && def.repeat.state().is_none())
}

impl<F: Follower> Follow<F> {
    /// Begins `F` over events track `input` of run `input_run` in `store` with `settings`, as a run of `store` written
    /// with `options` that shows over its track once it holds an item, over `range` of the timeline or all of it when
    /// `None`. `resolve` finds the API snapshots a field needs that the items' bundle leaves out: a quantity's `Fixed`,
    /// such as a burst's peak.
    ///
    /// # Errors
    ///
    /// The producer's for an input or settings it refuses, or when the store refuses the run.
    pub fn begin(
        store: &Arc<Store>,
        (input_run, input): (RunId, TrackId),
        (settings, options): (&F::Settings, RunOptions),
        (range, resolve): (Option<ClockSpan>, Resolve<'_, '_>),
    ) -> Result<Self, F::Error> {
        let held = store.read_run(input_run)?;
        let producer = F::begin(store, (input_run, held.chain_of(input), input), (settings, options), resolve)?;
        let track = producer.track();
        Ok(Self {
            store: Arc::clone(store),
            held,
            input,
            producer,
            track,
            range,
            shown: false,
        })
    }

    /// The result's run.
    pub fn run(&self) -> RunId {
        self.producer.run()
    }

    /// The result's track: the store holds it once the producer adds it.
    pub fn track(&self) -> TrackId {
        self.track
    }

    /// Items written so far.
    pub fn written(&self) -> u64 {
        self.producer.written()
    }

    /// Reads at most `STEP_EVENTS_MAX` of the input's events sealed since the last step and writes what they make,
    /// sealed, so the store's readers find it.
    ///
    /// # Errors
    ///
    /// The producer's when the input cannot be read or an item not written.
    pub fn step(&mut self) -> Result<Followed, F::Error> {
        let followed = self.producer.catch_up_by(self.held.chain_of(self.input), STEP_EVENTS_MAX)?;
        self.producer.seal()?;
        if !self.shown && self.producer.written() > 0 {
            super::show(&self.store, (self.run(), self.track), self.range)?;
            self.shown = true;
        }
        Ok(followed)
    }

    /// Writes what is left and closes the result's run, shown over its track if it holds an item: what is written is
    /// the whole result. A result stopped early closes so too; the caller drops its run where it is not wanted.
    ///
    /// # Errors
    ///
    /// The producer's when an item is not written or the run does not close.
    pub fn finish(self) -> Result<(RunClosed, u64), F::Error> {
        let (run, track) = (self.run(), self.track);
        let closed = self.producer.finish()?;
        let written = written_of(&self.store, run, track)?;
        if !self.shown && written > 0 {
            super::show(&self.store, (run, track), self.range)?;
        }
        Ok((closed, written))
    }

    /// The result that run `run` of `store` holds; `None` for a run of another producer, or one whose record names no
    /// events input or settings this version reads.
    pub fn of_run(store: &Store, run: RunId) -> Option<Recorded<F::Settings>> {
        let (input, settings) = recorded::input_of::<F::Settings>(store, run, F::PRODUCER)?;
        let described = store.described(run).ok()?;
        let Some(track) = described.tracks.values().next().map(describe::track_def_id) else {
            let track = F::track_to_come(store, (run, input), &settings)?;
            return Some(Recorded { input, settings, track, written: 0 });
        };
        let written = written_of(store, run, track).ok()?;
        Some(Recorded { input, settings, track, written })
    }
}

/// The items track `track` of run `run` of `store` holds: none before the producer adds it.
fn written_of(store: &Store, run: RunId, track: TrackId) -> Result<u64, StoreError> {
    if store.described(run)?.track_by_id(track).is_none() {
        return Ok(0);
    }
    Ok(store.read_run(run)?.chain_of(track).sealed_end(track)?.items)
}

impl<F: Follower + Send + 'static> crate::analysis::Producer for Follow<F>
where
    F::Error: core::error::Error,
{
    type Error = F::Error;

    fn run(&self) -> RunId {
        Self::run(self)
    }

    fn written(&self) -> u64 {
        Self::written(self)
    }

    fn step(&mut self) -> Result<crate::analysis::Stepped, F::Error> {
        let followed = Self::step(self)?;
        Ok(crate::analysis::Stepped::of(followed.read, followed.sealed))
    }

    fn finish(self) -> Result<u64, F::Error> {
        Self::finish(self).map(|(_, written)| written)
    }
}
