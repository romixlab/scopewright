//! The runs of scripts: a thread for each, what stops and pauses it, and what is told of it.

use crate::api::{Api, Items};
use crate::check::message;
use crate::end::LeftOn;
use crate::host::{Args, Call, Go, Host, HostError, StreamId};
use crate::language::{Fault, FaultKind, Language};
use crate::limits::{Limits, Steps};
use crate::lock::locked;
use crate::output::Output;
use crate::table::Table;
use crate::value::Value;
use atomic_waker::AtomicWaker;
use core::fmt;
use core::future::poll_fn;
use core::task::{Poll, Waker};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use sw_api_types::{ActorId, SessionId, SessionTime};
use sw_script_api::{
    LINES_PAGE_MAX, OutputPageOwned, RUNS_KEPT_MAX, RunProgress, SCRIPT_RUNS_MAX, ScriptErrorOwned, ScriptId, ScriptRevision,
    ScriptRunEventOwned, ScriptRunId, ScriptRunOwned, ScriptRunStateOwned, ScriptUse, TextPlace,
};
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::units::Line;
use ww_si::{Count, Index, Nanos};

/// Most streams a script has open at once.
const STREAMS_MAX: usize = 32;

/// The session's time, as a run waits on it.
pub trait Time: Send + Sync {
    /// The time now.
    fn now(&self) -> SessionTime;

    /// Ready once `at` is reached.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()>;
}

/// What a run leaves behind when it ends, by the person's setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AtEnd {
    /// Lists what is still on, each with what switches it off.
    #[default]
    ListLeftOn,
    /// Puts back the values from before the run.
    // TODO(SCR-1): the values from before; until the run keeps them, it lists what is on
    PutBack,
    /// Says nothing.
    Nothing,
}

/// Whose run it is, and of what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunOf {
    /// The session whose script it is.
    pub session: SessionId,
    /// The script.
    pub script: ScriptId,
    /// The revision of its text.
    pub revision: ScriptRevision,
    /// What it is.
    pub used_as: ScriptUse,
    /// The actor its calls are recorded as.
    pub actor: ActorId,
    /// Who started it.
    pub started_by: ActorId,
}

/// All a run starts with.
pub struct NewRun {
    /// Whose it is.
    pub of: RunOf,
    /// The text.
    pub text: String,
    /// Its language.
    pub language: Arc<dyn Language>,
    /// The commands, as the script's actor.
    pub api: Api,
    /// The commands there are.
    pub table: Arc<Table>,
    /// The time.
    pub time: Arc<dyn Time>,
    /// What it may use.
    pub limits: Limits,
    /// What it leaves behind.
    pub at_end: AtEnd,
    /// Dropped as the run ends: what holds the script's connection.
    pub keep: Box<dyn Send>,
}

/// Why a run did not start.
#[derive(Debug)]
pub enum StartError {
    /// [SCRIPT_RUNS_MAX] run already.
    Full,
    /// No thread for it: there is none on the web.
    Thread(std::io::Error),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full => write!(f, "{SCRIPT_RUNS_MAX} scripts run already"),
            Self::Thread(error) => write!(f, "no thread for the script: {error}"),
        }
    }
}

impl core::error::Error for StartError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Full => None,
            Self::Thread(error) => Some(error),
        }
    }
}

/// Stops and pauses a run, from any thread.
#[derive(Debug, Default)]
pub struct Control {
    stopped: AtomicBool,
    paused: Mutex<bool>,
    resumed: Condvar,
    /// When the time of an `on_end` is over; a stop no longer counts then.
    ends: Mutex<Option<SessionTime>>,
    waker: AtomicWaker,
}

impl Control {
    /// Ends the script at its next step; a wait ends at once.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.waker.wake();
        self.pause(false);
    }

    /// Holds the script at its next step, or lets it go on. A stopped one is not held.
    pub fn pause(&self, paused: bool) {
        let paused = paused && !self.is_stopped();
        *locked(&self.paused) = paused;
        self.resumed.notify_all();
    }

    /// Whether the run was stopped.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn is_paused(&self) -> bool {
        *locked(&self.paused)
    }

    /// Waits on this thread while the run is paused.
    fn hold(&self) {
        let paused = locked(&self.paused);
        let held = self.resumed.wait_while(paused, |paused| *paused && !self.is_stopped());
        drop(held.unwrap_or_else(PoisonError::into_inner));
    }

    /// Whether the script is to end now.
    fn is_over(&self, time: &dyn Time) -> bool {
        match *locked(&self.ends) {
            Some(end) => time.now().raw() >= end.raw(),
            None => self.is_stopped(),
        }
    }

    /// Ready once the script is to end.
    async fn over(&self, time: &dyn Time) {
        let end = *locked(&self.ends);
        if let Some(end) = end {
            return time.sleep_until(end).await;
        }
        poll_fn(|cx| {
            self.waker.register(cx.waker());
            if self.is_stopped() { Poll::Ready(()) } else { Poll::Pending }
        })
        .await;
    }
}

/// What is told of a run.
struct Shown {
    state: ScriptRunStateOwned,
    at: Option<TextPlace>,
    progress: Option<RunProgress>,
    steps: Steps,
    output: Output,
    left_on: LeftOn,
    ended: Option<SessionTime>,
    /// Raised by each change a follower is told.
    version: u64,
    wakers: Vec<Waker>,
}

/// One run.
struct Run {
    id: ScriptRunId,
    of: RunOf,
    started: SessionTime,
    control: Control,
    shown: Mutex<Shown>,
}

impl Run {
    /// Changes what is shown and wakes the followers.
    fn change(&self, change: impl FnOnce(&mut Shown)) {
        let wakers = {
            let mut shown = locked(&self.shown);
            change(&mut shown);
            shown.version += 1;
            core::mem::take(&mut shown.wakers)
        };
        for waker in wakers {
            waker.wake();
        }
    }

    fn info(&self, shown: &Shown) -> ScriptRunOwned {
        ScriptRunOwned {
            run: self.id,
            script: self.of.script,
            revision: self.of.revision,
            used_as: self.of.used_as,
            actor: self.of.actor,
            started_by: self.of.started_by,
            started: self.started,
            ended: shown.ended,
            state: match &shown.state {
                ScriptRunStateOwned::Computing if self.control.is_paused() => ScriptRunStateOwned::Paused,
                state => state.clone(),
            },
            at: shown.at,
            progress: shown.progress,
            steps: shown.steps,
            lines: shown.output.printed(),
            left_on: shown.left_on.list(),
        }
    }
}

/// Every run of the app, the ended ones up to [RUNS_KEPT_MAX].
#[derive(Default)]
pub struct Runs(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    runs: BTreeMap<ScriptRunId, Arc<Run>>,
    last: u32,
}

/// A run that started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Started(pub ScriptRunId);

impl fmt::Debug for Runs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(locked(&self.0).runs.keys()).finish()
    }
}

impl Runs {
    /// Starts `new` on a thread of its own.
    ///
    /// # Errors
    ///
    /// [StartError].
    pub fn start(&self, new: NewRun) -> Result<Started, StartError> {
        let run = {
            let mut kept = locked(&self.0);
            let running = kept.runs.values().filter(|run| locked(&run.shown).ended.is_none()).count();
            if running >= SCRIPT_RUNS_MAX {
                return Err(StartError::Full);
            }
            while kept.runs.len() >= RUNS_KEPT_MAX {
                let ended = kept.runs.iter().find(|(_, run)| locked(&run.shown).ended.is_some()).map(|(id, _)| *id);
                let Some(oldest) = ended else { break };
                kept.runs.remove(&oldest);
            }
            kept.last += 1;
            let id = ScriptRunId(kept.last);
            let run = Arc::new(Run {
                id,
                of: new.of,
                started: new.time.now(),
                control: Control::default(),
                shown: Mutex::new(Shown {
                    state: ScriptRunStateOwned::Computing,
                    at: None,
                    progress: None,
                    steps: Count::new(0),
                    output: Output::new(new.limits),
                    left_on: LeftOn::default(),
                    ended: None,
                    version: 1,
                    wakers: Vec::new(),
                }),
            });
            kept.runs.insert(id, run.clone());
            run
        };
        let id = run.id;
        let thread = std::thread::Builder::new().name(format!("script {}", id.0));
        if let Err(error) = thread.spawn(move || work(new, &run)) {
            locked(&self.0).runs.remove(&id);
            return Err(StartError::Thread(error));
        }
        Ok(Started(id))
    }

    fn run(&self, run: ScriptRunId) -> Option<Arc<Run>> {
        locked(&self.0).runs.get(&run).cloned()
    }

    /// Whose `run` is; `None` for an unknown one.
    #[must_use]
    pub fn of(&self, run: ScriptRunId) -> Option<RunOf> {
        self.run(run).map(|run| run.of)
    }

    /// The runs of `session`, the newest first.
    #[must_use]
    pub fn list(&self, session: SessionId) -> MaxLen<Vec<ScriptRunOwned>, RUNS_KEPT_MAX> {
        let runs: Vec<_> = locked(&self.0)
            .runs
            .values()
            .rev()
            .filter(|run| run.of.session == session)
            .take(RUNS_KEPT_MAX)
            .cloned()
            .collect();
        let infos = runs.iter().map(|run| run.info(&locked(&run.shown))).collect();
        MaxLen::new(infos).expect("at most RUNS_KEPT_MAX were taken")
    }

    /// How `run` goes; `None` for an unknown one.
    #[must_use]
    pub fn status(&self, run: ScriptRunId) -> Option<ScriptRunOwned> {
        let run = self.run(run)?;
        let shown = locked(&run.shown);
        Some(run.info(&shown))
    }

    /// Stops `run`. False for an unknown one.
    #[must_use]
    pub fn stop(&self, run: ScriptRunId) -> bool {
        self.run(run).is_some_and(|run| {
            run.control.stop();
            true
        })
    }

    /// Pauses `run`, or lets it go on. False for an unknown one.
    #[must_use]
    pub fn pause(&self, run: ScriptRunId, paused: bool) -> bool {
        self.run(run).is_some_and(|run| {
            run.control.pause(paused);
            run.change(|_| {});
            true
        })
    }

    /// Stops every run of `session`, which closes.
    pub fn stop_all(&self, session: SessionId) {
        for run in locked(&self.0).runs.values().filter(|run| run.of.session == session) {
            run.control.stop();
        }
    }

    /// At most `limit` lines `run` printed, from `from` on.
    #[must_use]
    pub fn output(&self, run: ScriptRunId, from: Index<Line, u32>, limit: u16) -> Option<OutputPageOwned> {
        Some(locked(&self.run(run)?.shown).output.page(from, limit))
    }

    /// Follows `run`: its state as it is, then each change and each line.
    #[must_use]
    pub fn follow(&self, run: ScriptRunId) -> Option<Follow> {
        let run = self.run(run)?;
        Some(Follow { run, told: 0, next: Index::new(0), lines: Vec::new() })
    }
}

/// The events of one run.
pub struct Follow {
    run: Arc<Run>,
    /// The version last told.
    told: u64,
    next: Index<Line, u32>,
    /// Lines taken and not told yet, the last first.
    lines: Vec<ScriptRunEventOwned>,
}

impl Follow {
    /// The next event; `None` once the run ended and all is told.
    pub async fn next(&mut self) -> Option<ScriptRunEventOwned> {
        poll_fn(|cx| {
            if let Some(line) = self.lines.pop() {
                return Poll::Ready(Some(line));
            }
            let mut shown = locked(&self.run.shown);
            let page = shown.output.page(self.next, u16::try_from(LINES_PAGE_MAX).unwrap_or(u16::MAX));
            if let Some(last) = page.lines.last() {
                self.next = Index::new(last.line.get().saturating_add(1));
                self.lines = page.lines.into_inner().into_iter().rev().map(ScriptRunEventOwned::Printed).collect();
                return Poll::Ready(self.lines.pop());
            }
            if self.told < shown.version {
                self.told = shown.version;
                return Poll::Ready(Some(ScriptRunEventOwned::Info(self.run.info(&shown))));
            }
            if shown.ended.is_some() {
                return Poll::Ready(None);
            }
            if !shown.wakers.iter().any(|waker| waker.will_wake(cx.waker())) {
                shown.wakers.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }
}

impl fmt::Debug for Follow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Follow")
            .field("run", &self.run.id)
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}

/// Notes the end of a run also when its thread panics.
struct Ending<'r> {
    run: &'r Run,
    time: Arc<dyn Time>,
    at_end: AtEnd,
    result: Option<Result<(), Fault>>,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        let broke = || {
            let message = "the script's thread broke: this is a bug of the app".to_owned();
            Err(Fault { kind: FaultKind::Script, at: None, message })
        };
        let state = match self.result.take().unwrap_or_else(broke) {
            Ok(()) => ScriptRunStateOwned::Done,
            Err(fault) if fault.kind == FaultKind::Stopped => ScriptRunStateOwned::Stopped,
            Err(fault) => {
                let error = ScriptErrorOwned { at: fault.at, message: message(&fault.message) };
                ScriptRunStateOwned::Failed { error }
            }
        };
        let now = self.time.now();
        self.run.change(|shown| {
            shown.state = state;
            shown.ended = Some(now);
            if self.at_end == AtEnd::Nothing {
                shown.left_on = LeftOn::default();
            }
        });
    }
}

/// The work of a run's thread.
fn work(new: NewRun, run: &Arc<Run>) {
    let NewRun { text, language, api, table, time, limits, at_end, keep, .. } = new;
    // the end is told first, then the script's connection leaves
    let _keep = keep;
    let mut ending = Ending { run, time: time.clone(), at_end, result: None };
    let host = RunHost {
        run: run.clone(),
        api,
        table,
        time,
        limits,
        streams: Mutex::default(),
    };
    let host: Arc<dyn Host> = Arc::new(host);
    ending.result = Some(language.run(&text, &host, &limits));
}

/// The open streams of a run; one that is waited on is out of the map.
#[derive(Default)]
struct Streams {
    open: BTreeMap<StreamId, Items>,
    last: u32,
}

/// The [Host] of a run: the command API through its gate.
pub struct RunHost {
    run: Arc<Run>,
    api: Api,
    table: Arc<Table>,
    time: Arc<dyn Time>,
    limits: Limits,
    streams: Mutex<Streams>,
}

impl RunHost {
    /// Waits for `future` on this thread, shown as `state`, unless the script is to end first.
    fn wait<T>(&self, state: ScriptRunStateOwned, future: impl Future<Output = T>) -> Result<T, HostError> {
        self.run.control.hold();
        if self.run.control.is_over(&*self.time) {
            return Err(HostError::Stopped);
        }
        let before = self.show(state);
        let done = async { Some(future.await) };
        let over = async {
            self.run.control.over(&*self.time).await;
            None
        };
        let done = futures_lite::future::block_on(futures_lite::future::or(done, over));
        self.show(before);
        done.ok_or(HostError::Stopped)
    }

    /// Shows `state` and answers the one before.
    fn show(&self, state: ScriptRunStateOwned) -> ScriptRunStateOwned {
        let mut before = ScriptRunStateOwned::Computing;
        self.run.change(|shown| before = core::mem::replace(&mut shown.state, state));
        before
    }
}

/// The state of a run that waits for the answer of `path`.
fn calling(path: &str) -> ScriptRunStateOwned {
    MaxLen::new(path.to_owned()).map_or(ScriptRunStateOwned::Waiting, |path| ScriptRunStateOwned::Calling { path })
}

fn failed(error: impl fmt::Display) -> HostError {
    HostError::Failed(error.to_string())
}

impl Host for RunHost {
    fn table(&self) -> &Arc<Table> {
        &self.table
    }

    fn call(&self, call: &Call) -> Result<Value, HostError> {
        let value = self.wait(calling(&call.path), self.api.call(&self.table, call))?.map_err(failed)?;
        locked(&self.run.shown).left_on.did(&call.path, &call.op, &self.table);
        Ok(value)
    }

    fn open(&self, path: &str, args: &Args) -> Result<StreamId, HostError> {
        if locked(&self.streams).open.len() >= STREAMS_MAX {
            return Err(HostError::Failed(format!("a script has at most {STREAMS_MAX} streams open")));
        }
        let items = self.wait(calling(path), self.api.open(&self.table, path, args))?.map_err(failed)?;
        let mut streams = locked(&self.streams);
        streams.last += 1;
        let id = StreamId(streams.last);
        streams.open.insert(id, items);
        Ok(id)
    }

    fn next(&self, stream: StreamId, until: Option<SessionTime>) -> Result<Option<Value>, HostError> {
        let Some(mut items) = locked(&self.streams).open.remove(&stream) else {
            return Err(HostError::Failed("the stream is closed".to_owned()));
        };
        let item = async {
            match until {
                Some(until) => {
                    let late = async {
                        self.time.sleep_until(until).await;
                        Ok(None)
                    };
                    futures_lite::future::or(items.next(), late).await
                }
                None => items.next().await,
            }
        };
        let item = self.wait(ScriptRunStateOwned::Waiting, item);
        locked(&self.streams).open.insert(stream, items);
        item?.map_err(failed)
    }

    fn close(&self, stream: StreamId) {
        let closed = locked(&self.streams).open.remove(&stream);
        drop(closed);
    }

    fn now(&self) -> SessionTime {
        self.time.now()
    }

    fn sleep_until(&self, at: SessionTime) -> Result<(), HostError> {
        self.wait(ScriptRunStateOwned::Waiting, self.time.sleep_until(at))
    }

    fn print(&self, text: &str) {
        let now = self.time.now();
        self.run.change(|shown| shown.output.print(now, text));
    }

    fn progress(&self, progress: RunProgress) {
        self.run.change(|shown| shown.progress = Some(progress));
    }

    fn at(&self, place: TextPlace) {
        // looked at with the next change: a running line needs no event of its own
        locked(&self.run.shown).at = Some(place);
    }

    fn step(&self, steps: Steps) -> Go {
        {
            let mut shown = locked(&self.run.shown);
            shown.steps = Steps::new(shown.steps.get().saturating_add(steps.get()));
        }
        self.run.control.hold();
        if self.run.control.is_over(&*self.time) { Go::End } else { Go::On }
    }

    fn ending(&self) {
        let length = i64::from(self.limits.end_max.get()) * 1_000_000;
        let end = SessionTime::new(Nanos::new(self.time.now().raw().saturating_add(length)));
        *locked(&self.run.control.ends) = Some(end);
        self.run.control.pause(false);
        self.show(ScriptRunStateOwned::Ending);
    }
}
