//! The analyses of a track the session runs as jobs: the bursts of a series (TL-15), the rate of an events track
//! (TL-17). Each is a producer of eventfull whose result is a run of its own, shown over its track at once.
//!
//! A command checks its settings and begins the result's run; then a task of its own reads the input and writes the
//! result, the lane growing as it comes. A track takes an analysis several times, each a result lane of its own with
//! its own settings (TL-249), told apart by eventfull's result instance. A run of a track keeps one result of each
//! lane, a part of it (module `lane`, TL-244): new settings cancel and drop the one before. The job checks its stop flag between
//! steps; a job whose result was dropped or replaced drops its own run when it stops.
//!
//! A result's run records its input and its settings, so a project saved with it holds them: the list of a store the
//! session has not read yet is made from the runs of that producer it shows ([Kind::found]). A save also writes each
//! result's recipe as an item of the project ([recipes]), which an opened project computes again from where it lacks
//! the data (module `recipes`).
//!
//! The setting of its kind says whether a result's data goes into the project (TL-230): one its setting always saves,
//! over a saved input, is written there from its start; any other is an unsaved run of eventfull, held in RAM and
//! counted in the session's memory, which a save keeps once the setting allows ([keep]), the person keeps from its
//! lane ([keep_one], TL-242), and an opened project otherwise computes again.

mod keep;
pub(crate) mod lane;
mod leave;
pub(crate) mod span;

pub use keep::{adopt_unsaved, bound_unsaved};
pub(crate) use keep::{keep, keep_one};
pub(crate) use leave::leave;
pub(crate) use span::Window;

use crate::jobs::{Ended, Stop};
use crate::work::{Host, Reply, Work, locked};
use eventfull_core::ClockSpan;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorId, LimitError, LookupError, RunId, SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::{RunOptions, Store};
use sw_capture::{Captures, Tick, TickSpan};
use sw_items::derived::{DerivedData, DerivedOwned};
use sw_producers::Recorded;
use sw_session_api::{ChangeKind, JobId, ResultLane, SessionError};
use sw_settings::{AddedRun, AnalysisSettings, SaveData};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::exact_units::{Fixed, Range, prefix::Milli, units::Ratio};

/// How much of a job is done, in thousandths: 0 to 1000.
pub(crate) type Done = Fixed<Ratio, Milli, u16, Range<0, 1000>>;

/// What one step of a producer came to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stepped {
    /// How much of what its input holds sealed it read.
    pub(crate) done: Done,
    /// Whether it read all of it.
    pub(crate) all: bool,
}

impl Stepped {
    /// `read` of the `sealed` units of the input.
    pub(crate) fn of<U>(read: Count<U, u64>, sealed: Count<U, u64>) -> Self {
        let Some(sealed) = core::num::NonZeroU64::new(sealed.get()) else {
            return Self { done: Done::bounded(1000), all: true };
        };
        let read = read.get().min(sealed.get());
        let done = read.saturating_mul(1000) / sealed;
        let done = Done::try_new(u16::try_from(done).unwrap_or(1000)).unwrap_or(Done::bounded(1000));
        Self { done, all: read == sealed.get() }
    }
}

/// An analysis' producer, as its job runs it.
pub(crate) trait Producer: Send + 'static {
    /// Why it did not step or close.
    type Error: core::error::Error;

    /// The result's run.
    fn run(&self) -> RunId;

    /// What it wrote so far: bursts, windows.
    fn written(&self) -> u64;

    /// Reads what the input holds sealed since the last step and writes what it closes, sealed, so the store's readers
    /// find it.
    ///
    /// # Errors
    ///
    /// [Self::Error] when the input cannot be read or the result not written.
    fn step(&mut self) -> Result<Stepped, Self::Error>;

    /// Writes what is still open and closes the result's run: what it holds then.
    ///
    /// # Errors
    ///
    /// [Self::Error] when the rest is not written or the run does not close.
    fn finish(self) -> Result<u64, Self::Error>;
}

/// A result of an analysis found in a store: its input, its settings and its track.
pub(crate) struct Found<S> {
    /// The track it is of.
    pub(crate) input: TrackRef,
    /// Which of the kind's result lanes over the track it is a part of.
    pub(crate) lane: ResultLane,
    pub(crate) settings: S,
    /// The result's track in its run.
    pub(crate) output: TrackId,
    /// What it holds: bursts, windows.
    pub(crate) written: u64,
    /// The span of session time its lane covers alone (TL-255); `None`, every run whole.
    pub(crate) span: Option<TimeRange>,
}

impl<S> Found<S> {
    /// The result of `settings` on lane `lane` that reads the track `input` of a run, written to `output` of its own
    /// run, holding `written`; with `read`, the ticks of its input it read, a part of a span analysis, placed by
    /// `captures`. `None` for a span `captures` cannot place.
    pub(crate) fn of(
        ((run, track), read): ((RunId, TrackId), Option<TickSpan>),
        (lane, settings): (ResultLane, S),
        (output, written): (TrackId, u64),
        captures: &Captures,
    ) -> Option<Self> {
        let span = span::of_read(captures, run, read)?;
        Some(Self {
            input: TrackRef { run, track },
            lane,
            settings,
            output,
            written,
            span,
        })
    }
}

/// A producer whose results a store holds as [Recorded]: how a run is read back, and its settings on the wire.
pub(crate) trait Recording {
    /// The settings its runs record.
    type Settings;
    /// Its settings on the wire.
    type Wire;

    /// The result run `run` of `store` holds; `None` for a run of another producer.
    fn recorded(store: &Store, run: RunId) -> Option<Recorded<Self::Settings>>;

    /// The ticks of its input `settings` read; `None`, all of them.
    fn read(settings: &Self::Settings) -> Option<TickSpan>;

    /// The lane and settings `settings` say on the wire; `None` for settings the wire cannot say.
    fn wire(settings: Self::Settings) -> Option<(ResultLane, Self::Wire)>;
}

/// The result of `R` run `run` of `captures`' store holds: a [Kind]'s `found`. `None` for another run, settings the
/// wire cannot say or a span `captures` cannot place.
pub(crate) fn found<R: Recording>(captures: &Captures, run: RunId) -> Option<Found<R::Wire>> {
    let recorded = R::recorded(captures.store(), run)?;
    let read = R::read(&recorded.settings);
    Found::of((recorded.input, read), R::wire(recorded.settings)?, (recorded.track, recorded.written), captures)
}

/// One kind of analysis: its command, its list in the session and how a store's results are found.
pub(crate) struct Kind<S: 'static> {
    /// The command a job names: "session.analyses.start".
    pub(crate) path: &'static str,
    /// The phase a job is in while it runs: "finding".
    pub(crate) phase: &'static str,
    /// The name of a job's task.
    pub(crate) task: &'static str,
    /// The eventfull producer whose runs hold the results, as a run's record names it.
    pub(crate) producer: &'static str,
    /// Most results a session keeps.
    pub(crate) max: usize,
    /// The session's results of this kind.
    pub(crate) results: fn(&Work) -> &Mutex<Results<S>>,
    /// The result that run `run` of the captures' store holds; `None` for a run of another producer.
    pub(crate) found: fn(&Captures, RunId) -> Option<Found<S>>,
    /// Whether a save keeps a result's data, as the settings say (TL-230).
    pub(crate) save: fn(&AnalysisSettings) -> SaveData,
    /// Whether a run placed on a lane later gets its part at once, as the settings say (TL-244).
    pub(crate) added: fn(&AnalysisSettings) -> AddedRun,
    /// Whether the analysis reads a track of a run of a store.
    pub(crate) reads: fn(&Store, TrackRef) -> bool,
}

/// A result of the session.
pub(crate) struct Entry<S> {
    /// The track it is of.
    pub(crate) input: TrackRef,
    /// Which of the kind's result lanes over the track it is a part of.
    pub(crate) lane: ResultLane,
    pub(crate) settings: S,
    /// The span of session time its lane covers alone (TL-255); `None`, every run whole.
    pub(crate) span: Option<TimeRange>,
    /// Its job; `None` for a result found in an opened project.
    pub(crate) job: Option<JobId>,
    /// The result's run and its track.
    pub(crate) output: TrackRef,
    /// What it wrote: bursts, windows.
    pub(crate) written: u64,
    /// The job's flag to stop while it runs; `None` once its run is closed, when the run is the list's to drop.
    running: Option<Stop>,
    /// Kept by the person while the store had no folder to save it into: the next save keeps it (TL-242).
    kept: bool,
}

/// The session's results of one kind, one per input track and lane, of the store the session counted last.
pub(crate) struct Results<S> {
    /// Which of the session's stores the entries are of; `None` before the first read.
    store: Option<u64>,
    entries: Vec<Entry<S>>,
    /// The results the jobs still wrote when the session left their store, until [leave] drops them there.
    left: Vec<RunId>,
}

impl<S> Default for Results<S> {
    fn default() -> Self {
        Self { store: None, entries: Vec::new(), left: Vec::new() }
    }
}

impl<S> Results<S> {
    /// The entries of store `store` of `captures`: those of another store are forgotten, and the results the store
    /// shows are found in it.
    fn of(&mut self, kind: &Kind<S>, (store, captures): (u64, &Captures)) -> &mut Vec<Entry<S>> {
        if self.store != Some(store) {
            self.forget();
            self.store = Some(store);
            self.entries = shown(kind, captures);
        }
        &mut self.entries
    }
}

/// The results of `kind` that `captures` shows, at most [Kind::max].
fn shown<S>(kind: &Kind<S>, captures: &Captures) -> Vec<Entry<S>> {
    let store = captures.store();
    let Ok(snapshot) = store.snapshot() else { return Vec::new() };
    let runs: BTreeSet<RunId> = snapshot.layers.values().flatten().map(|layer| layer.run).collect();
    let found = runs.into_iter().filter_map(|run| Some((run, (kind.found)(captures, run)?)));
    let entries = found.map(|(run, found)| Entry {
        input: found.input,
        lane: found.lane,
        settings: found.settings,
        span: found.span,
        job: None,
        output: TrackRef { run, track: found.output },
        written: found.written,
        running: None,
        kept: false,
    });
    entries.take(kind.max).collect()
}

/// The session's store now: which of its stores it is, and its captures.
fn store_now<H: Host>(session: &H) -> (u64, Captures) {
    let captures = session.tapes().captures().clone();
    (session.store(), captures)
}

/// Runs `kind` over `input` with `settings` on lane `lane` as a job of `actor`, in place of that lane's result before:
/// `begin` begins its producer in the session's captures, its run written with the options given, over the window
/// given, and names the result's track. A lane over `span` reads and shows that span of `input` alone (TL-255).
///
/// # Errors
///
/// [span::uncovered] for a span that covers none of `input`'s run; what `begin` answers.
pub(crate) fn start<H: Host, S: Send + 'static, P: Producer>(
    kind: &'static Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    (input, (lane, span), settings): (TrackRef, (ResultLane, Option<TimeRange>), S),
    begin: impl FnOnce(&Captures, RunOptions, Window) -> Reply<(P, TrackId)>,
) -> Reply<JobId> {
    let (store, captures) = store_now(&**session);
    room(kind, &mut locked((kind.results)(session.work())), (store, &captures), (input, lane))?;
    let window = span::window(&**session, &captures, input, span).ok_or_else(span::uncovered)?;
    let nonce = nonce_of(&**session, &captures, input)?;
    let storage = keep::storage(kind, &**session, &captures, input);
    let options = RunOptions { nonce, storage, ..RunOptions::deterministic() };
    let (producer, track) = begin(&captures, options, window)?;
    let output = TrackRef { run: producer.run(), track };
    let Ok((job, stop)) = session.work().jobs().start(kind.path, actor, kind.phase) else {
        close(kind, &captures, producer, true);
        return Err(CallError::Api(SessionError::Limit {
            limit: LimitError::TooMany { max: sw_session_api::JOBS_MAX as u32 },
        }));
    };
    let entry = Entry {
        input,
        lane,
        settings,
        span,
        job: Some(job),
        output,
        written: 0,
        running: Some(stop.clone()),
        kept: false,
    };
    let old = match put(kind, &mut locked((kind.results)(session.work())), (store, &captures), entry) {
        Ok(old) => old,
        Err(full) => {
            close(kind, &captures, producer, true);
            session.work().jobs().end(job, Ended::Cancelled);
            return Err(full);
        }
    };
    if let Some(old) = old {
        retire(&captures, &old);
    }
    spawn(kind, (session, actor), captures, producer, (job, stop));
    Ok(job)
}

/// The span of the timeline a result over `input` shows over: that over which `input`'s run shows on its track, else
/// the span of the session's run from its start to its end, on the clock the run counts; `None`, all of it, for a run
/// that shows over all of it and has not ended. A part of a lane of several files so shows over its own file alone
/// (TL-244).
fn range_of<H: Host>(session: &H, captures: &Captures, input: TrackRef) -> Option<ClockSpan> {
    if let Some(range) = put_range(captures, input) {
        return Some(range);
    }
    let tapes = session.tapes();
    let (_, run) = tapes.run(input.run)?;
    let place = run.place();
    let own = |time: SessionTime| Some(Tick(time.raw().checked_sub(place.shift.0)?));
    let span = TickSpan::new(own(run.start())?, own(run.end()?)?)?;
    Some(ClockSpan { clock: place.clock, span })
}

/// Where the newest put of `input`'s run on its track shows it in `captures`' store; `None` for a run no put shows over
/// a range.
fn put_range(captures: &Captures, input: TrackRef) -> Option<ClockSpan> {
    let snapshot = captures.store().snapshot().ok()?;
    let layer = snapshot.layers(input.track).iter().rev().find(|layer| layer.run == input.run);
    layer.and_then(|layer| layer.range)
}

/// Refused when a new result, over `input` on a lane, finds the list of store `store` full.
fn room<S>(kind: &Kind<S>, list: &mut Results<S>, store: (u64, &Captures), (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    let entries = list.of(kind, store);
    if !entries.iter().any(|e| (e.input, e.lane) == (input, lane)) && entries.len() >= kind.max {
        let max = u32::try_from(kind.max).unwrap_or(u32::MAX);
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
    }
    Ok(())
}

/// Lists `entry` in place of the result of its input on its lane: the one it replaces.
fn put<S>(kind: &Kind<S>, list: &mut Results<S>, store: (u64, &Captures), entry: Entry<S>) -> Reply<Option<Entry<S>>> {
    room(kind, list, store, (entry.input, entry.lane))?;
    let entries = list.of(kind, store);
    let old = entries
        .iter()
        .position(|e| (e.input, e.lane) == (entry.input, entry.lane))
        .map(|at| entries.remove(at));
    entries.push(entry);
    Ok(old)
}

/// A nonce for a run of the session, refused for an input on a run the session does not hold: a run of its tapes, or
/// the run of a result it shows, such as the bursts a rate counts.
fn nonce_of<H: Host>(session: &H, captures: &Captures, input: TrackRef) -> Reply<u64> {
    let mut tapes = session.tapes();
    if tapes.run(input.run).is_none() && !shown_run(captures, input.run) {
        return Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTape }));
    }
    Ok(tapes.take_nonce())
}

/// Whether run `run` shows over a track of `captures`.
fn shown_run(captures: &Captures, run: RunId) -> bool {
    let Ok(snapshot) = captures.store().snapshot() else { return false };
    snapshot.layers.values().flatten().any(|layer| layer.run == run)
}

/// Starts the task that runs job `job` of `actor`; a task that cannot start fails the job.
fn spawn<H: Host, S: Send + 'static, P: Producer>(
    kind: &'static Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    captures: Captures,
    producer: P,
    (job, stop): (JobId, Stop),
) {
    let task = Arc::clone(session);
    let work = Box::pin(async move {
        run(kind, &*task, &captures, producer, (job, &stop));
        H::job_ended(&task, actor);
    });
    if let Err(error) = session.spawn(kind.task, work) {
        failed(kind, &error);
        settle(kind, &**session, job, None);
        session.work().jobs().end(job, Ended::Failed("no task started"));
    }
    session.note(ChangeKind::Jobs);
}

/// The session's results of `kind`, of its store now, each as `info` says it.
pub(crate) fn list<H: Host, S, T>(kind: &Kind<S>, session: &H, info: impl Fn(&Entry<S>) -> T) -> Vec<T> {
    let (store, captures) = store_now(session);
    let mut list = locked((kind.results)(session.work()));
    list.of(kind, (store, &captures)).iter().map(info).collect()
}

/// The recipes of the session's results of `kind`, of its store now: a result whose job still runs is saved in part.
pub(crate) fn recipes<H: Host, S>(kind: &Kind<S>, session: &H) -> Vec<DerivedOwned> {
    let (store, captures) = store_now(session);
    let mut list = locked((kind.results)(session.work()));
    let entries = list.of(kind, (store, &captures));
    entries.iter().filter_map(|entry| recipe(kind, &captures, entry)).collect()
}

/// The recipe of `entry`, as its run's record holds it; `None`, logged, for a record that does not read or does not
/// fit an item.
fn recipe<S>(kind: &Kind<S>, captures: &Captures, entry: &Entry<S>) -> Option<DerivedOwned> {
    let record = captures.store().run_record(entry.output.run);
    let recipe = record.ok().and_then(|record| {
        Some(DerivedOwned {
            producer: MaxLen::new(record.producer.id).ok()?,
            settings: MaxLen::new(record.settings?.value).ok()?,
            input_run: entry.input.run,
            input_track: entry.input.track,
            run: entry.output.run,
            data: if captures.store().is_unsaved(entry.output.run) {
                DerivedData::NotSaved
            } else if entry.running.is_some() {
                DerivedData::Part
            } else {
                DerivedData::Whole
            },
        })
    });
    if recipe.is_none() {
        logweaver_marks::warn!(name: "analysis.no_recipe", "a result of {job} has no recipe to save", job: str = kind.path);
    }
    recipe
}

/// The run of the result of `kind` that job `job` writes, of the session's store now.
pub(crate) fn output_of<H: Host, S>(kind: &Kind<S>, session: &H, job: JobId) -> Option<RunId> {
    let (store, captures) = store_now(session);
    let mut list = locked((kind.results)(session.work()));
    list.of(kind, (store, &captures))
        .iter()
        .find(|entry| entry.job == Some(job))
        .map(|entry| entry.output.run)
}

/// Drops lane `lane` of `kind` over the track of `input`, every part of it (TL-244): their jobs are cancelled and
/// their runs hidden.
pub(crate) fn drop_one<H: Host, S>(kind: &Kind<S>, session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    match drop_where(kind, session, |entry| entry.input.track == input.track && entry.lane == lane) {
        0 => Err(CallError::Api(SessionError::NotFound)),
        _ => Ok(()),
    }
}

/// Drops the results of `kind` over the tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host, S>(kind: &Kind<S>, session: &H, runs: &[RunId]) {
    drop_where(kind, session, |entry| runs.contains(&entry.input.run));
}

/// Drops the results of `kind` in the session's store now that `gone` names: how many.
fn drop_where<H: Host, S>(kind: &Kind<S>, session: &H, gone: impl Fn(&Entry<S>) -> bool) -> usize {
    let (store, captures) = store_now(session);
    let mut list = locked((kind.results)(session.work()));
    let entries = core::mem::take(list.of(kind, (store, &captures)));
    let (gone, kept): (Vec<_>, Vec<_>) = entries.into_iter().partition(|entry| gone(entry));
    list.entries = kept;
    drop(list);
    for old in &gone {
        retire(&captures, old);
    }
    if !gone.is_empty() {
        session.note(ChangeKind::Jobs);
    }
    gone.len()
}

/// Takes `old` off the timeline: a job still running is asked to stop and drops its run then ([settle]), the run of
/// one that ended is dropped from `captures` now.
fn retire<S>(captures: &Captures, old: &Entry<S>) {
    match &old.running {
        Some(stop) => stop.ask(),
        None => drop_run(captures, old.output.run),
    }
}

/// Runs the job: steps until all the input holds sealed is read or the job is asked to stop.
fn run<H: Host, S, P: Producer>(kind: &Kind<S>, session: &H, captures: &Captures, mut producer: P, (job, stop): (JobId, &Stop)) {
    let ended = loop {
        if stop.asked() {
            break Ok(false);
        }
        let stepped = match producer.step() {
            Ok(stepped) => stepped,
            // asked to stop as its store closed under it
            Err(_) if stop.asked() => break Ok(false),
            Err(error) => break Err(error),
        };
        set_written(kind, session, job, producer.written());
        session.work().jobs().progress(job, stepped.done.unbounded(), kind.phase);
        if stepped.all {
            break Ok(true);
        }
    };
    let result = producer.run();
    let written = close(kind, captures, producer, false);
    if !settle(kind, session, job, written) {
        drop_run(captures, result);
    }
    let end = match &ended {
        Ok(true) => Ended::Done,
        Ok(false) => Ended::Cancelled,
        Err(error) => {
            failed(kind, error);
            Ended::Failed(&error.to_string())
        }
    };
    session.work().jobs().end(job, end);
    session.note(ChangeKind::Jobs);
}

/// Notes that job `job` no longer runs, its run closed with `written` written: whether its result is still listed, its
/// run then the list's to drop; else the job drops it.
fn settle<H: Host, S>(kind: &Kind<S>, session: &H, job: JobId, written: Option<u64>) -> bool {
    let mut list = locked((kind.results)(session.work()));
    let entry = list.entries.iter_mut().find(|entry| entry.job == Some(job));
    entry
        .map(|entry| {
            entry.running = None;
            entry.written = written.unwrap_or(entry.written);
        })
        .is_some()
}

/// Notes what job `job` wrote so far.
fn set_written<H: Host, S>(kind: &Kind<S>, session: &H, job: JobId, written: u64) {
    let mut list = locked((kind.results)(session.work()));
    let entry = list.entries.iter_mut().find(|entry| entry.job == Some(job));
    if let Some(entry) = entry.filter(|entry| entry.written != written) {
        entry.written = written;
        drop(list);
        session.note(ChangeKind::Jobs);
    }
}

/// Closes the run of `producer`, what is still open written, and hides it when `dropped`: what it holds.
fn close<S, P: Producer>(kind: &Kind<S>, captures: &Captures, producer: P, dropped: bool) -> Option<u64> {
    let result = producer.run();
    let closed = producer.finish();
    if dropped {
        drop_run(captures, result);
    }
    match closed {
        Ok(written) => Some(written),
        Err(error) => {
            failed(kind, &error);
            None
        }
    }
}

/// Drops run `run` of `captures`, a result no longer shown; nothing is left to drop in a store closed since.
fn drop_run(captures: &Captures, run: RunId) {
    let dropped = captures.drop_run(run);
    if let Err(error) = dropped.or_else(|error| if error.closed() { Ok(()) } else { Err(error) }) {
        logweaver_marks::warn!(
            name: "analysis.not_dropped",
            "a result's run was not dropped: {error}",
            error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
        );
    }
}

/// An analysis of `kind` did not begin, run or close because of `error`.
pub(crate) fn failed<S>(kind: &Kind<S>, error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "analysis.failed",
        "{job} failed: {error}",
        job: str = kind.path,
        error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
    );
}

/// The runs that draw on the lane of `track` in `store`: those its puts show, then those this process writes that
/// hold it, such as a recording that runs.
pub fn runs_over(store: &Store, track: TrackId) -> Vec<RunId> {
    let Ok(shown) = store.snapshot() else { return Vec::new() };
    let put: BTreeSet<_> = shown.layers(track).iter().map(|layer| layer.run).collect();
    let written = shown.runs.iter().filter(|(run, written)| !put.contains(run) && written.tracks.contains_key(&track));
    let written: Vec<RunId> = written.map(|(run, _)| *run).collect();
    put.into_iter().chain(written).collect()
}
