//! The analyses of a track the session runs as jobs: the bursts of a series (TL-15), the rate of an events track
//! (TL-17). Each is a producer of eventfull whose result is a run of its own, shown over its track at once.
//!
//! A command checks its settings and begins the result's run; then a task of its own reads the input and writes the
//! result, the lane growing as it comes. A track takes an analysis several times, each a result lane of its own with
//! its own settings (TL-249), told apart by eventfull's result instance. A run of a track keeps one result of each
//! lane, a part of it (module `lane`, TL-244): new settings cancel and drop the one before. The job checks its stop flag between
//! steps; a job whose result was dropped or replaced drops its own run when it stops. A result computed again with the
//! settings it has shows until its new one does (module `replace`, TL-330).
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

pub(crate) mod added;
mod begin;
mod found;
mod growth;
mod keep;
pub(crate) mod lane;
mod leave;
pub(crate) mod replace;
mod run;
pub(crate) mod several;
pub(crate) mod span;
pub(crate) mod whole;

pub(crate) use begin::{Begun, On, start_all};
pub(crate) use found::{Found, Recording, found};
pub use keep::{adopt_unsaved, bound_unsaved};
pub(crate) use keep::{keep, keep_one, unsaved};
pub(crate) use leave::leave;
pub(crate) use span::Window;

use crate::jobs::Stop;
use crate::work::{Host, Reply, Work, locked};
use eventfull_core::{ClockSpan, TrackKindOwned};
use run::close;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use sw_analyses_api::ResultLane;
use sw_api_types::{ActorId, LimitError, LookupError, RunId, SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::eventfull_store::{RunOptions, RunSnapshot, Store, StoreSnapshot};
use sw_capture::{Captures, Tick, TickSpan};
use sw_items::derived::{DerivedData, DerivedOwned};
use sw_reader::spread_of;
use sw_session_api::{ChangeKind, JobId, SessionError};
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
    /// What it read, in the input's units: a step that moves it not read nothing.
    pub(crate) read: u64,
    /// Whether it read all of it.
    pub(crate) all: bool,
    /// How many units its input holds sealed.
    pub(crate) sealed: u64,
}

impl Stepped {
    /// `read` of the `sealed` units of the input.
    pub(crate) fn of<U>(read: Count<U, u64>, sealed: Count<U, u64>) -> Self {
        let Some(sealed) = core::num::NonZeroU64::new(sealed.get()) else {
            return Self {
                done: Done::bounded(1000),
                read: read.get(),
                all: true,
                sealed: 0,
            };
        };
        let read = read.get().min(sealed.get());
        let done = read.saturating_mul(1000) / sealed;
        let done = Done::try_new(u16::try_from(done).unwrap_or(1000)).unwrap_or(Done::bounded(1000));
        Self { done, read, all: read == sealed.get(), sealed: sealed.get() }
    }

    /// The one of `self` and `other` that is behind.
    fn behind(self, other: Self) -> Self {
        if (other.all, other.read) < (self.all, self.read) {
            other
        } else {
            self
        }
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

    /// The track it reads beside its input, for one of two (TL-283): its job waits for that one too while it is written.
    fn second(&self) -> Option<TrackRef> {
        None
    }

    /// Reads what the input holds sealed since the last step, what its writer sealed meanwhile included, and writes
    /// what it closes, sealed, so the store's readers find it.
    ///
    /// # Errors
    ///
    /// [Self::Error] when the input cannot be read or the result not written.
    fn step(&mut self) -> Result<Stepped, Self::Error>;

    /// Shows the result over its track from now on, empty or not; one that shows already stays as it is. One of a new
    /// lane shows as it begins, one that takes the place of a result once it holds something, or is done (TL-330).
    ///
    /// # Errors
    ///
    /// [Self::Error] when the store refuses it.
    fn show(&mut self) -> Result<(), Self::Error>;

    /// Shows the result over `ranges` of the timeline alone, what its input's run covers now that it ended. A
    /// producer whose result shows with no end until then does.
    ///
    /// # Errors
    ///
    /// [Self::Error] when the store refuses it.
    fn show_over(&mut self, _ranges: &[ClockSpan]) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Writes what is still open and closes the result's run: what it holds then.
    ///
    /// # Errors
    ///
    /// [Self::Error] when the rest is not written or the run does not close.
    fn finish(self) -> Result<u64, Self::Error>;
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
    /// Whether a lane begins the part of a run still written by itself; else that run waits until it closes. Once
    /// begun, a part of either kind grows with its run and ends once that does (TL-300).
    pub(crate) live: bool,
}

/// A result of the session.
pub(crate) struct Entry<S> {
    /// The track it is of: the run written in place of the one it read, where that was computed again (TL-330).
    pub(crate) input: TrackRef,
    /// The run it read.
    read: RunId,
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
    /// The results of its lane it takes the place of once it shows; none reads what it does (TL-330).
    before: Vec<Entry<S>>,
    /// Its new one was refused or failed: only the person computes it again.
    refused: bool,
}

impl<S> Entry<S> {
    /// Whether it still shows what it read of a run another was written in place of.
    fn waits(&self) -> bool {
        self.read != self.input.run
    }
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
        read: found.input.run,
        lane: found.lane,
        settings: found.settings,
        span: found.span,
        job: None,
        output: TrackRef { run, track: found.output },
        written: found.written,
        running: None,
        kept: false,
        before: Vec::new(),
        refused: false,
    });
    entries.take(kind.max).collect()
}

/// The session's store now: which of its stores it is, and its captures.
fn store_now<H: Host>(session: &H) -> (u64, Captures) {
    let captures = session.tapes().captures().clone();
    (session.store(), captures)
}

/// Runs `kind` over `input` with `settings` on lane `lane` as a job of `actor`, in place of that lane's result before:
/// [start_all] of the one lane.
///
/// # Errors
///
/// As [start_all].
pub(crate) fn start<H: Host, S: PartialEq + Send + 'static, P: Producer>(
    kind: &'static Kind<S>,
    session: (&Arc<H>, ActorId),
    (input, (lane, span), settings): (TrackRef, (ResultLane, Option<TimeRange>), S),
    begin: impl Fn(&Captures, RunOptions, Window) -> Reply<(P, TrackId)>,
) -> Reply<JobId> {
    let begin = |captures: &Captures, options, window, _: &On<S>| begin(captures, options, window);
    start_all(kind, session, (input, vec![(lane, span, settings)]), begin).map(|begun| begun.job)
}

/// The span of the timeline a result over `input` shows over: that over which `input`'s run shows on its track, else
/// the span of the session's run from its start to its end, on the clock the run counts; `None`, all of it, for a run
/// that shows over all of it and has not ended. A part of a lane of several files so shows over its own file alone
/// (TL-244). A result not shown yet, as its job just began, shows where what it reads does.
fn range_of<H: Host>(session: &H, captures: &Captures, input: TrackRef) -> Option<ClockSpan> {
    if let Some(range) = put_range(captures, input) {
        return Some(range);
    }
    let tapes = session.tapes();
    let Some((_, run)) = tapes.run(input.run) else {
        drop(tapes);
        return if shown_run(captures, input.run) {
            None
        } else {
            range_read(session, captures, input.run)
        };
    };
    let place = run.place();
    let own = |time: SessionTime| Some(Tick(time.raw().checked_sub(place.shift.0)?));
    let span = TickSpan::new(own(run.start())?, own(run.end()?)?)?;
    Some(ClockSpan { clock: place.clock, span })
}

/// The span of the timeline what the result written to `run` reads shows over: the range its record names, else that of
/// its input.
fn range_read<H: Host>(session: &H, captures: &Captures, run: RunId) -> Option<ClockSpan> {
    let record = captures.store().run_record(run).ok()?;
    let input = record.inputs.first()?;
    let read = input.tracks.first()?;
    read.range
        .or_else(|| range_of(session, captures, TrackRef { run: input.run, track: read.identity.id() }))
}

/// Where the newest put of `input`'s run on its track shows it in `captures`' store; `None` for a run no put shows over
/// a range.
fn put_range(captures: &Captures, input: TrackRef) -> Option<ClockSpan> {
    let snapshot = captures.store().snapshot().ok()?;
    let layer = snapshot.layers(input.track).iter().rev().find(|layer| layer.run == input.run);
    layer.and_then(|layer| layer.range)
}

/// Refused when new results over `input` on `lanes`, beside those these replace, pass the most of the list of store
/// `store`.
fn room<S>(kind: &Kind<S>, list: &mut Results<S>, store: (u64, &Captures), (input, lanes): (TrackRef, &[ResultLane])) -> Reply<()> {
    let entries = list.of(kind, store);
    let replaced = entries.iter().filter(|e| e.input == input && lanes.contains(&e.lane)).count();
    if entries.len().saturating_sub(replaced).saturating_add(lanes.len()) > kind.max {
        let max = u32::try_from(kind.max).unwrap_or(u32::MAX);
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
    }
    Ok(())
}

/// A nonce for a run of the session, refused for an input on a run the session does not hold: a run of its tapes, or
/// the run of a result it shows or writes, such as the bursts a rate counts.
fn nonce_of<H: Host>(session: &H, captures: &Captures, input: TrackRef) -> Reply<u64> {
    let mut tapes = session.tapes();
    if tapes.run(input.run).is_none() && !shown_run(captures, input.run) && !captures.store().is_written(input.run) {
        return Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTape }));
    }
    Ok(tapes.take_nonce())
}

/// Whether run `run` shows over a track of `captures`.
fn shown_run(captures: &Captures, run: RunId) -> bool {
    let Ok(snapshot) = captures.store().snapshot() else { return false };
    snapshot.layers.values().flatten().any(|layer| layer.run == run)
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
        retire(session, &captures, old);
    }
    if !gone.is_empty() {
        session.note(ChangeKind::Jobs);
    }
    gone.len()
}

/// Takes `old` off the timeline, and what it was to replace: a job still running is asked to stop and drops its run
/// then ([replace::settle]), the run of one that ended is dropped from `captures` now. No list of results is locked.
fn retire<H: Host, S>(session: &H, captures: &Captures, old: &Entry<S>) {
    for before in &old.before {
        retire(session, captures, before);
    }
    match &old.running {
        Some(stop) => stop.ask(),
        None => replace::let_go(session, captures, old.output.run),
    }
    if old.waits() && captures.store().run_record(old.read).is_ok() {
        replace::let_go(session, captures, old.read);
    }
}

/// Drops run `run` of `captures`, a result no longer shown. One whose memory the store let go no longer counts among
/// what scripts and agents add.
fn drop_run<H: Host>(session: &H, captures: &Captures, run: RunId) {
    let is_unsaved = captures.store().is_unsaved(run);
    discard(captures, run);
    if is_unsaved && !captures.store().is_unsaved(run) {
        session.tapes().uncount_run(run);
    }
}

/// Drops run `run` of `captures`, a result not shown; nothing is left to drop in a store closed since.
pub(crate) fn discard(captures: &Captures, run: RunId) {
    let dropped = captures.drop_run(run);
    if let Err(error) = dropped.or_else(|error| if error.closed() { Ok(()) } else { Err(error) }) {
        logweaver_marks::warn!(
            name: "analysis.not_dropped",
            "a result's run was not dropped: {error}",
            error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
        );
    }
}

/// Starts `work`, the whole of a job of `kind` and `actor`: the session hears when it ended. Where no task starts, `refused`
/// ends the job.
pub(crate) fn spawn<H: Host, S>(
    kind: &Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    work: impl Future<Output = ()> + Send + 'static,
    refused: impl FnOnce(),
) {
    let host = Arc::clone(session);
    let work = Box::pin(async move {
        work.await;
        H::job_ended(&host, actor);
    });
    if let Err(error) = session.spawn(kind.task, work) {
        failed(kind, &error);
        refused();
        return;
    }
    session.note(ChangeKind::Jobs);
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

/// The tracks that `written`, a run this process writes in `store`, draws by itself; `shown` is what the store shows.
/// Its series and banks of signals are read from what it defines: one whose samples are all sealed has no open frames, and its writer goes
/// on. A series that a put shows is drawn by the put's run alone: a new result keeps off that lane until it holds
/// something, and a recording has a put of its own from its start.
pub(crate) fn writes(store: &Store, (shown, written): (&StoreSnapshot, &RunSnapshot)) -> BTreeSet<TrackId> {
    let mut tracks: BTreeSet<TrackId> = written.tracks.keys().copied().collect();
    if !written.kept_back
        && let Ok(described) = store.described(written.run)
    {
        let own: BTreeSet<TrackId> = described.own_tracks().collect();
        // the deviations of means show with the means (TL-387)
        let is_sampled = |kind: &TrackKindOwned| matches!(kind, TrackKindOwned::Series(_) | TrackKindOwned::Levels(_));
        let series = described.tracks.values().filter(|track| is_sampled(&track.kind) && spread_of(track).is_none());
        let alone = |track: &TrackId| !own.contains(track) && shown.layers(*track).is_empty();
        tracks.extend(series.map(track_def_id).filter(alone));
    }
    tracks
}

/// The runs that draw on the lane of `track` in `store`, each once: those its puts show, the oldest put first, then
/// those this process writes that hold it, such as a recording that runs.
pub fn runs_over(store: &Store, track: TrackId) -> Vec<RunId> {
    let Ok(shown) = store.snapshot() else { return Vec::new() };
    let mut seen = BTreeSet::new();
    let put = shown.layers(track).iter().map(|layer| layer.run);
    let mut runs: Vec<RunId> = put.filter(|run| seen.insert(*run)).collect();
    let written = shown
        .runs
        .iter()
        .filter(|(run, written)| !seen.contains(run) && writes(store, (&shown, written)).contains(&track));
    runs.extend(written.map(|(run, _)| *run));
    runs
}
