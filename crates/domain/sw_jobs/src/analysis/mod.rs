//! The analyses of a track the session runs as jobs: the bursts of a series (TL-15), the rate of an events track
//! (TL-17). Each is a producer of eventfull whose result is a run of its own, shown over its track at once.
//!
//! A command checks its settings and begins the result's run; then a task of its own reads the input and writes the
//! result, the lane growing as it comes. A track keeps one result of each analysis: new settings cancel and drop the
//! one before. The job checks its stop flag between steps; a job whose result was dropped or replaced drops its own run
//! when it stops.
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

use crate::jobs::{Ended, Stop};
use crate::work::{Host, Reply, Work, bounded, locked};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorId, LimitError, LookupError, RunId, TrackId, TrackRef};
use sw_capture::Captures;
use sw_capture::eventfull_store::{MEMORY_BYTES_MIN, RunOptions, Storage, Store};
use sw_items::derived::{DerivedData, DerivedOwned};
use sw_session_api::{ChangeKind, JobId, SessionError};
use sw_settings::{AnalysisSettings, Bytes, SaveData};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_api::ww_error::{CommonErrorOwned, DetailOwned};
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
    pub(crate) settings: S,
    /// The result's track in its run.
    pub(crate) output: TrackId,
    /// What it holds: bursts, windows.
    pub(crate) written: u64,
}

impl<S> Found<S> {
    /// The result of `settings` that reads the track `input` of a run, written to `output` of its own run, holding
    /// `written`.
    pub(crate) fn of((run, track): (RunId, TrackId), settings: S, output: TrackId, written: u64) -> Self {
        Self { input: TrackRef { run, track }, settings, output, written }
    }
}

/// One kind of analysis: its command, its list in the session and how a store's results are found.
pub(crate) struct Kind<S: 'static> {
    /// The command a job names: "session.find_bursts".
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
    /// The result that run `run` of a store holds; `None` for a run of another producer.
    pub(crate) found: fn(&Store, RunId) -> Option<Found<S>>,
    /// Whether a save keeps a result's data, as the settings say (TL-230).
    pub(crate) save: fn(&AnalysisSettings) -> SaveData,
}

/// A result of the session.
pub(crate) struct Entry<S> {
    /// The track it is of.
    pub(crate) input: TrackRef,
    pub(crate) settings: S,
    /// Its job; `None` for a result found in an opened project.
    pub(crate) job: Option<JobId>,
    /// The result's run and its track.
    pub(crate) output: TrackRef,
    /// What it wrote: bursts, windows.
    pub(crate) written: u64,
    captures: Captures,
    /// The job's flag to stop while it runs; `None` once its run is closed, when the run is the list's to drop.
    running: Option<Stop>,
}

/// The session's results of one kind, one per input track, of the store the session counted last.
pub(crate) struct Results<S> {
    /// Which of the session's stores the entries are of; `None` before the first read.
    store: Option<u64>,
    entries: Vec<Entry<S>>,
}

impl<S> Default for Results<S> {
    fn default() -> Self {
        Self { store: None, entries: Vec::new() }
    }
}

impl<S> Results<S> {
    /// The entries of store `store` of `captures`: those of another store are forgotten, and the results the store
    /// shows are found in it.
    fn of(&mut self, kind: &Kind<S>, (store, captures): (u64, &Captures)) -> &mut Vec<Entry<S>> {
        if self.store != Some(store) {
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
    let found = runs.into_iter().filter_map(|run| Some((run, (kind.found)(store, run)?)));
    let entries = found.map(|(run, found)| Entry {
        input: found.input,
        settings: found.settings,
        job: None,
        output: TrackRef { run, track: found.output },
        written: found.written,
        captures: captures.clone(),
        running: None,
    });
    entries.take(kind.max).collect()
}

/// The session's store now: which of its stores it is, and its captures.
fn store_now<H: Host>(session: &H) -> (u64, Captures) {
    let captures = session.tapes().captures().clone();
    (session.store(), captures)
}

/// Runs `kind` over `input` with `settings` as a job of `actor`, in place of a result before: `begin` begins its producer
/// in the session's captures, its run written with the options given, and names the result's track.
pub(crate) fn start<H: Host, S: Send + 'static, P: Producer>(
    kind: &'static Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    (input, settings): (TrackRef, S),
    begin: impl FnOnce(&Captures, RunOptions) -> Reply<(P, TrackId)>,
) -> Reply<JobId> {
    let (store, captures) = store_now(&**session);
    room(kind, &mut locked((kind.results)(session.work())), (store, &captures), input)?;
    let nonce = nonce_of(&**session, &captures, input)?;
    let storage = storage(kind, &**session, &captures, input);
    let options = RunOptions { nonce, storage, ..RunOptions::deterministic() };
    let (producer, track) = begin(&captures, options)?;
    let output = TrackRef { run: producer.run(), track };
    let Ok((job, stop)) = session.work().jobs().start(kind.path, actor, kind.phase) else {
        close(kind, &captures, producer, true);
        return Err(CallError::Api(SessionError::Limit {
            limit: LimitError::TooMany { max: sw_session_api::JOBS_MAX as u32 },
        }));
    };
    let entry = Entry {
        input,
        settings,
        job: Some(job),
        output,
        written: 0,
        captures: captures.clone(),
        running: Some(stop.clone()),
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
        retire(&old);
    }
    spawn(kind, session, captures, producer, (job, stop));
    Ok(job)
}

/// Where the result of `kind` over `input` is written: into the project when its setting always saves it and its input
/// is saved, else into RAM as an unsaved run, bounded by the session's memory. A saved run may not read an unsaved one.
fn storage<H: Host, S>(kind: &Kind<S>, session: &H, captures: &Captures, input: TrackRef) -> Storage {
    let store = captures.store();
    if (kind.save)(&session.analysis()) == SaveData::Always && !store.is_unsaved(input.run) {
        return Storage::Saved;
    }
    bound_unsaved(captures, session.memory_max());
    Storage::Unsaved { bytes_max: unsaved_max(session.memory_max()) }
}

/// The bytes an unsaved result may hold in a session of `memory_max`, and all of them together.
fn unsaved_max(memory_max: Bytes) -> u64 {
    memory_max.get().max(MEMORY_BYTES_MIN)
}

/// Bounds the unsaved results of `captures` by `memory_max`, each and all together: past it their oldest data goes.
pub fn bound_unsaved(captures: &Captures, memory_max: Bytes) {
    let store = captures.store();
    let max = unsaved_max(memory_max);
    let runs = store.unsaved_runs();
    let total = store.set_unsaved_total_bytes_max(max);
    let each = runs.into_iter().map(|run| store.set_unsaved_bytes_max(run, max));
    if let Some(Err(error)) = core::iter::once(total).chain(each).find(Result::is_err) {
        logweaver_marks::warn!(
            name: "analysis.not_bounded",
            "the unsaved results were not bounded: {error}",
            error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
        );
    }
}

/// Saves into the project each unsaved result of `kind` whose job ended and whose setting in `settings` keeps it at its
/// size now. One whose bound dropped data is left to be computed again whole, as is one the store refuses to save: in
/// a memory or spilled store eventfull refuses it (TL-230).
pub(crate) fn keep<H: Host, S>(kind: &Kind<S>, session: &H, settings: &AnalysisSettings) {
    let save = (kind.save)(settings);
    let (store, captures) = store_now(session);
    let runs: Vec<RunId> = {
        let mut list = locked((kind.results)(session.work()));
        let entries = list.of(kind, (store, &captures));
        entries.iter().filter(|entry| entry.running.is_none()).map(|entry| entry.output.run).collect()
    };
    let store = captures.store();
    for run in runs.into_iter().filter(|run| store.is_unsaved(*run)) {
        let kept = store.unsaved_held(run).map(|held| held.dropped_pieces == 0 && save.keeps(Bytes::new(held.bytes)));
        if let Err(error) = kept.and_then(|kept| if kept { store.save_run(run).map(drop) } else { Ok(()) }) {
            logweaver_marks::warn!(
                name: "analysis.not_kept",
                "a result of {job} was not saved: {error}",
                job: str = kind.path,
                error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
            );
        }
    }
}

/// Saves result `output` of `kind` into the project of `session` from now on, whatever its setting says (TL-242):
/// `None` when no result of `kind` is written to `output`. Refused for a result some of whose data its RAM bound let
/// go, and when the store refuses the save.
pub(crate) fn keep_one<H: Host, S>(kind: &Kind<S>, session: &H, output: TrackRef) -> Option<Reply<()>> {
    let (store, captures) = store_now(session);
    let found = locked((kind.results)(session.work()))
        .of(kind, (store, &captures))
        .iter()
        .any(|e| e.output == output);
    if !found {
        return None;
    }
    let store = captures.store();
    if !store.is_unsaved(output.run) {
        return Some(Ok(()));
    }
    let saved = store.unsaved_held(output.run).and_then(|held| {
        if held.dropped_pieces > 0 {
            return Ok(Err(not_kept("part of it was let go past its RAM bound; it is computed again on open")));
        }
        store.save_run(output.run).map(|_| Ok(()))
    });
    Some(saved.unwrap_or_else(|error| Err(not_kept(&format!("{error}")))))
}

/// The answer to a keep the session cannot do, for `reason`.
fn not_kept(reason: &str) -> CallError<SessionError> {
    let reason = DetailOwned::Text(bounded(reason));
    CallError::Common(CommonErrorOwned::WrongState { reason }.into())
}

/// Refused when a new result finds the list of store `store` full.
fn room<S>(kind: &Kind<S>, list: &mut Results<S>, store: (u64, &Captures), input: TrackRef) -> Reply<()> {
    let entries = list.of(kind, store);
    if !entries.iter().any(|e| e.input == input) && entries.len() >= kind.max {
        let max = u32::try_from(kind.max).unwrap_or(u32::MAX);
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
    }
    Ok(())
}

/// Lists `entry` in place of the result of its input: the one it replaces.
fn put<S>(kind: &Kind<S>, list: &mut Results<S>, store: (u64, &Captures), entry: Entry<S>) -> Reply<Option<Entry<S>>> {
    room(kind, list, store, entry.input)?;
    let entries = list.of(kind, store);
    let old = entries.iter().position(|e| e.input == entry.input).map(|at| entries.remove(at));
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

/// Starts the task that runs job `job`; a task that cannot start fails the job.
fn spawn<H: Host, S: Send + 'static, P: Producer>(
    kind: &'static Kind<S>,
    session: &Arc<H>,
    captures: Captures,
    producer: P,
    (job, stop): (JobId, Stop),
) {
    let task = Arc::clone(session);
    let work = Box::pin(async move { run(kind, &*task, &captures, producer, (job, &stop)) });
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

/// The run of the result of `kind` over `input`, of the session's store now.
pub(crate) fn output_of<H: Host, S>(kind: &Kind<S>, session: &H, input: TrackRef) -> Option<RunId> {
    let (store, captures) = store_now(session);
    let mut list = locked((kind.results)(session.work()));
    list.of(kind, (store, &captures))
        .iter()
        .find(|entry| entry.input == input)
        .map(|entry| entry.output.run)
}

/// Drops the result of `kind` over `input`: its job is cancelled and its run hidden.
pub(crate) fn drop_one<H: Host, S>(kind: &Kind<S>, session: &H, input: TrackRef) -> Reply<()> {
    let (store, captures) = store_now(session);
    let mut list = locked((kind.results)(session.work()));
    let entries = list.of(kind, (store, &captures));
    let at = entries.iter().position(|entry| entry.input == input);
    let old = entries.remove(at.ok_or(CallError::Api(SessionError::NotFound))?);
    drop(list);
    retire(&old);
    session.note(ChangeKind::Jobs);
    Ok(())
}

/// Drops the results of `kind` over the tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host, S>(kind: &Kind<S>, session: &H, runs: &[RunId]) {
    let mut list = locked((kind.results)(session.work()));
    let (gone, kept) = core::mem::take(&mut list.entries).into_iter().partition(|entry| runs.contains(&entry.input.run));
    list.entries = kept;
    drop(list);
    for old in &gone {
        retire(old);
    }
    if !gone.is_empty() {
        session.note(ChangeKind::Jobs);
    }
}

/// Takes `old` off the timeline: a job still running is asked to stop and drops its run then ([settle]), the run of
/// one that ended is dropped now.
fn retire<S>(old: &Entry<S>) {
    match &old.running {
        Some(stop) => stop.ask(),
        None => drop_run(&old.captures, old.output.run),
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

/// Drops run `run` of `captures`, a result no longer shown.
fn drop_run(captures: &Captures, run: RunId) {
    if let Err(error) = captures.drop_run(run) {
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
