//! What the analyses that follow an events track share (rate, filter, heat map): an eventfull producer run over an
//! events track of the store, its result a run of the same store shown over its track.
//!
//! [Follow::begin] registers the result's run with the store; the run shows over its track once the track holds an
//! item, over the span of the timeline it was begun for. Each [Follow::step] reads what the input holds sealed and
//! writes what it makes of it, so the caller reports progress and stops between steps. An input still written grows
//! between steps: each step first reads on its chain what its writer sealed since. [Follow::of_run] finds a result
//! again in a project opened later: its run's record names the input and the settings.

use super::edge::{self, Behind};
use super::{Recorded, recorded};
use eventfull_core::eventfull_time::Clock;
use eventfull_core::{ClockSpan, RunId, Tick, Ticks, TrackId, TrackKindOwned};
use eventfull_follow::{EventsInput, EventsProducer, Progress};
use eventfull_store::{HeldRun, JoinedReads, LateRead, RunClosed, RunOptions, Store, StoreError, describe};
use std::sync::Arc;
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_self::signature::Resolve;
use ww_si::Count;
use ww_si::units::Event;

/// Input events one step reads at most, so a job reports progress and stops between steps.
const STEP_EVENTS_MAX: u64 = 1 << 18;

/// How far a result got: the input's events read, of those it holds sealed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Followed {
    /// Events read: everything they make is written.
    pub read: Count<Event, u64>,
    /// Events the input holds sealed.
    pub sealed: Count<Event, u64>,
}

impl From<Progress> for Followed {
    fn from(progress: Progress) -> Self {
        Self {
            read: Count::new(progress.read),
            sealed: Count::new(progress.sealed),
        }
    }
}

/// When a result's run shows over its track.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shows {
    /// Once it holds an item, and it holds none yet.
    Waits,
    /// Now.
    Shown,
    /// When the caller shows it: begun with `RunOptions::kept_back`.
    KeptBack,
}

/// How the producer reads the events that came late to its input, which its count of events read goes by.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LateEvents {
    /// Each in its place: the input was closed when the producer began.
    InPlace,
    /// Apart from the run's own: the input was still written.
    Apart,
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
    /// When the run shows over its track.
    shows: Shows,
    /// The input's clock, how far before the last event read the result is complete, and what the events read count.
    behind: Option<(Clock, Ticks, LateEvents)>,
}

impl<F: EventsProducer> core::fmt::Debug for Follow<F> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        recorded::debug(f, F::PRODUCER, (self.input, self.producer.run().id(), self.track))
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

impl<F: Behind> Follow<F>
where
    F::Settings: DeserializeShrinkWrapOwned,
{
    /// Begins `F` over events track `input` of run `input_run` in `store` with `settings`, as a run of `store` written
    /// with `options` that shows over its track once it holds an item, over `range` of the timeline or all of it when
    /// `None`. With `RunOptions::kept_back` it stays off the timeline however much it holds: the caller shows its run
    /// when the time comes, as for a result made ahead of its use. `resolve` finds the API snapshots a field needs that
    /// the items' bundle leaves out: a quantity's `Fixed`, such as a burst's peak.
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
        let shows = if options.kept_back { Shows::KeptBack } else { Shows::Waits };
        let was_written = store.is_written(input_run);
        let producer = F::begin(store, (input_run, held.chain_of(input), input), settings, options, resolve)?;
        let late = match (was_written, store.is_written(input_run)) {
            (false, _) => Some(LateEvents::InPlace),
            (true, true) => Some(LateEvents::Apart),
            // it closed as the producer began: which of the two the producer took is not known, so no edge is said
            (true, false) => None,
        };
        let track = describe::track_def_id(producer.def());
        let clock = EventsInput::of(held.chain_of(input), input).ok().map(|input| input.clock);
        let behind = clock.and_then(|clock| F::behind(settings, &clock).zip(late).map(|(behind, late)| (clock, behind, late)));
        Ok(Self {
            store: Arc::clone(store),
            held,
            input,
            producer,
            track,
            range,
            shows,
            behind,
        })
    }

    /// The result's run.
    pub fn run(&self) -> RunId {
        self.producer.run().id()
    }

    /// The result's track: the store holds it once the producer adds it.
    pub fn track(&self) -> TrackId {
        self.track
    }

    /// Items written so far.
    pub fn written(&self) -> u64 {
        self.producer.written()
    }

    /// Reads at most `STEP_EVENTS_MAX` of the input's events sealed since the last step, those of a run still written
    /// included, and writes what they make, sealed, so the store's readers find it. The run's live edge moves with it.
    ///
    /// # Errors
    ///
    /// The producer's when the input cannot be read or an item not written.
    pub fn step(&mut self) -> Result<Followed, F::Error> {
        let input = self.input;
        let chain = match self.held.streams.get_mut(&input) {
            Some(chain) => chain,
            None => &mut self.held.events,
        };
        chain.refresh()?;
        let before = self.producer.written();
        let followed: Followed = self.producer.catch_up_by(self.held.chain_of(self.input), STEP_EVENTS_MAX)?.into();
        if self.producer.written() != before {
            self.producer.seal()?;
        }
        self.cover(followed)?;
        if self.shows == Shows::Waits && self.producer.written() > 0 {
            super::show(&self.store, (self.run(), self.track), self.range)?;
            self.shows = Shows::Shown;
        }
        Ok(followed)
    }

    /// Says how far the result is complete once `followed` is read.
    fn cover(&self, followed: Followed) -> Result<(), StoreError> {
        let Some((clock, behind, late)) = &self.behind else { return Ok(()) };
        let run = self.held.run_id();
        let late = match late {
            LateEvents::InPlace => self.store.late(run, self.input, LateRead::Whole)?,
            LateEvents::Apart => None,
        };
        let reads = JoinedReads::new(run, self.held.chain_of(self.input).event_reads(self.input)?, late);
        let last = edge::last_event(&reads, followed.read.get())?;
        if let Some(edge) = last.and_then(|last| last.0.checked_sub(behind.0)) {
            self.producer.run().cover_to(clock, Tick(edge));
        }
        Ok(())
    }

    /// Writes what is left and closes the result's run, shown over its track if it holds an item and is not
    /// kept back: what is written is the whole result. A result stopped early closes so too; the caller drops its run
    /// where it is not wanted.
    ///
    /// # Errors
    ///
    /// The producer's when an item is not written or the run does not close.
    pub fn finish(self) -> Result<(RunClosed, u64), F::Error> {
        let (run, track) = (self.run(), self.track);
        let closed = self.producer.finish()?;
        let written = written_of(&self.store, run, track)?;
        if self.shows == Shows::Waits && written > 0 {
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
            let track = F::track_of(store, run, input, &settings)?;
            return Some(Recorded { input, settings, track, written: 0 });
        };
        let written = written_of(store, run, track).ok()?;
        Some(Recorded { input, settings, track, written })
    }
}

/// The items track `track` of run `run` of `store` holds, those that came late to it included, a grid's time steps: none before
/// the producer adds it.
fn written_of(store: &Store, run: RunId, track: TrackId) -> Result<u64, StoreError> {
    let grid = match store.described(run)?.track_by_id(track) {
        Some(def) => describe::is_grid(def),
        None => return Ok(0),
    };
    let held = store.read_run(run)?;
    let chain = held.chain_of(track);
    if grid {
        return Ok(chain.grid_index(track)?.items().end);
    }
    let late = store.late(run, track, LateRead::Whole)?.map_or(0, |late| late.count());
    Ok(chain.sealed_end(track)?.items.saturating_add(late))
}
