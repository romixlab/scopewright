//! The runs of scripts: a thread for each, what stops and pauses it, and what is told of it.

use crate::api::Api;
use crate::check::message;
use crate::clean_up::CleansUp;
use crate::control::Control;
use crate::end::LeftOn;
use crate::guard::{Guards, Levels};
use crate::guarding::Guarding;
use crate::host::Host;
use crate::language::{Fault, FaultKind, Language};
use crate::limits::{Limits, Steps};
use crate::lock::locked;
use crate::output::{Output, OutputFile};
use crate::run_host::RunHost;
use crate::safe::{Declared, Safe};
use crate::stopping::join_older;
use crate::table::Table;
use core::fmt;
use core::future::poll_fn;
use core::task::{Poll, Waker};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorId, SessionId, SessionTime};
use sw_script_api::{
    LINES_PAGE_MAX, OutputPageOwned, RUNS_KEPT_MAX, RunProgress, SCRIPT_RUNS_MAX, ScriptErrorOwned, ScriptId, ScriptRevision,
    ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunStateOwned, ScriptUse, TextPlace,
};
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::units::Line;
use ww_si::{Count, Index, Nanos};

/// Shortest time between two events that tell how a run goes, in nanoseconds; its end is told at once.
const TOLD_EVERY: i64 = 200_000_000;

/// The session's time, as a run waits on it.
pub trait Time: Send + Sync {
    /// The time now.
    fn now(&self) -> SessionTime;

    /// Ready once `at` is reached.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()>;
}

/// What a run leaves behind when it ends, by the person's setting. One whose process died is always as [Self::PutBack].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AtEnd {
    /// Lists what is still on, each with what switches it off.
    #[default]
    ListLeftOn,
    /// Puts back the values of properties from before the run; lists the rest as [Self::ListLeftOn].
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
    /// Where it runs.
    pub on: ScriptRunOn,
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
    /// The values it declares as safe, each checked: the app sets those it wrote at any end, before [Self::at_end].
    pub safe: Vec<Safe>,
    /// Lets it take back what it did also when whoever started it is stopped or left; `None` for a run whose rights
    /// do not end.
    pub cleans_up: Option<Arc<dyn CleansUp>>,
    /// Takes the levels of the devices the script writes, for the case that the app dies (SCR-10); `None` for a run on
    /// devices nobody has to guard, such as the demo.
    pub guards: Option<Arc<dyn Guards>>,
    /// Where the output goes that is no longer kept: a folder of the app's data. `None` drops it.
    pub output_folder: Option<PathBuf>,
    /// Dropped as the run ends: what holds the script's connection.
    pub keep: Box<dyn Send>,
}

/// Why a run did not start.
#[derive(Debug)]
pub enum StartError {
    /// [SCRIPT_RUNS_MAX] run already.
    Full,
    /// Its project closes.
    Closing,
    /// No thread for it: there is none on the web.
    Thread(std::io::Error),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full => write!(f, "{SCRIPT_RUNS_MAX} scripts run already"),
            Self::Closing => f.write_str("the script's project closes"),
            Self::Thread(error) => write!(f, "no thread for the script: {error}"),
        }
    }
}

impl core::error::Error for StartError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Full | Self::Closing => None,
            Self::Thread(error) => Some(error),
        }
    }
}

/// What is told of a run.
pub(crate) struct Shown {
    pub(crate) state: ScriptRunStateOwned,
    pub(crate) at: Option<TextPlace>,
    pub(crate) progress: Option<RunProgress>,
    pub(crate) steps: Steps,
    pub(crate) output: Output,
    pub(crate) left_on: LeftOn,
    pub(crate) safe: Declared,
    pub(crate) ended: Option<SessionTime>,
    /// Raised by each change a follower is told.
    version: u64,
    /// When the followers were last woken for a step or a place.
    ticked: SessionTime,
    wakers: Vec<Waker>,
}

impl Shown {
    /// Wakes `waker` at the next change.
    fn wake(&mut self, waker: &Waker) {
        if !self.wakers.iter().any(|known| known.will_wake(waker)) {
            self.wakers.push(waker.clone());
        }
    }
}

/// One run.
pub(crate) struct Run {
    id: ScriptRunId,
    pub(crate) of: RunOf,
    started: SessionTime,
    pub(crate) time: Arc<dyn Time>,
    pub(crate) control: Control,
    pub(crate) shown: Mutex<Shown>,
    pub(crate) guarding: Guarding,
    /// The ids of the properties whose safe values were handed to a device, by their paths.
    pub(crate) guarded_paths: Mutex<BTreeMap<String, Vec<u32>>>,
    /// Apart from what is shown: nobody who looks at the run waits for the disk.
    file: Mutex<OutputFile>,
}

impl Run {
    /// Changes what is shown and wakes the followers.
    pub(crate) fn change(&self, change: impl FnOnce(&mut Shown)) {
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

    /// Changes what is shown, and wakes the followers only when they were not woken for this lately.
    pub(crate) fn tick(&self, change: impl FnOnce(&mut Shown)) {
        let now = self.time.now();
        let is_due = {
            let mut shown = locked(&self.shown);
            change(&mut shown);
            let is_due = now.raw().saturating_sub(shown.ticked.raw()) >= TOLD_EVERY;
            if is_due {
                shown.ticked = now;
            }
            is_due
        };
        if is_due {
            self.change(|_| {});
        }
    }

    /// Prints `text`; the lines that make room for it go to the file.
    pub(crate) fn print(&self, text: &str) {
        let now = self.time.now();
        let mut gone = Vec::new();
        self.change(|shown| gone = shown.output.print(now, text));
        let written = locked(&self.file).add(&gone);
        if let Err(error) = written {
            self.no_file(&error);
        }
    }

    /// Says once that the output goes to no file: the file takes nothing after an error.
    fn no_file(&self, error: &std::io::Error) {
        let now = self.time.now();
        let text = format!("the older output is lost, its file cannot be written: {error}");
        self.change(|shown| drop(shown.output.print(now, &text)));
    }

    /// Puts the lines still kept into the file too, when there is one.
    fn finish_file(&self) {
        if locked(&self.file).path().is_none() {
            return;
        }
        let kept = locked(&self.shown).output.kept();
        let written = locked(&self.file).finish(&kept);
        if let Err(error) = written {
            self.no_file(&error);
            return;
        }
        let file = locked(&self.file);
        let Some(path) = file.path().map(|path| path.display().to_string()) else {
            return;
        };
        let left_out = file.left_out().get();
        drop(file);
        let text = if left_out == 0 {
            format!("the whole output is in {path}")
        } else {
            format!("the output without {left_out} lines of its middle is in {path}")
        };
        let now = self.time.now();
        self.change(|shown| drop(shown.output.print(now, &text)));
    }

    /// Wakes `waker` at the next change of what is shown, its end among them. False when it ended already.
    pub(crate) fn wakes_at_end(&self, waker: &Waker) -> bool {
        let mut shown = locked(&self.shown);
        let goes_on = shown.ended.is_none();
        if goes_on {
            shown.wake(waker);
        }
        goes_on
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
                ScriptRunStateOwned::Computing | ScriptRunStateOwned::Waiting if self.control.is_paused() => ScriptRunStateOwned::Paused,
                state => state.clone(),
            },
            at: shown.at,
            progress: shown.progress,
            steps: shown.steps,
            lines: shown.output.printed(),
            left_on: shown.left_on.list(),
            on: self.of.on,
            guarded: self.guarded(),
        }
    }
}

/// Every run of the app, the ended ones up to [RUNS_KEPT_MAX].
#[derive(Default)]
pub struct Runs(pub(crate) Arc<Mutex<Kept>>);

#[derive(Default)]
pub(crate) struct Kept {
    pub(crate) runs: BTreeMap<ScriptRunId, Arc<Run>>,
    last: u32,
    /// The levels of the devices that runs hold.
    levels: Levels,
    /// The sessions no run starts in, as they close; one that two callers close is there twice.
    pub(crate) closing: Vec<SessionId>,
}

impl Kept {
    /// The ended run that makes room for another: the oldest, one that left something on only after all others.
    fn to_go(&self) -> Option<ScriptRunId> {
        let ended = self.runs.iter().filter_map(|(id, run)| {
            let shown = locked(&run.shown);
            shown.ended.is_some().then(|| (!shown.left_on.list().is_empty(), *id))
        });
        ended.min().map(|(_, id)| id)
    }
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
    pub fn start(&self, mut new: NewRun) -> Result<Started, StartError> {
        let run = {
            let mut kept = locked(&self.0);
            if kept.closing.contains(&new.of.session) {
                return Err(StartError::Closing);
            }
            let running = kept.runs.values().filter(|run| locked(&run.shown).ended.is_none()).count();
            if running >= SCRIPT_RUNS_MAX {
                return Err(StartError::Full);
            }
            while kept.runs.len() >= RUNS_KEPT_MAX {
                let Some(ended) = kept.to_go() else { break };
                kept.runs.remove(&ended);
            }
            kept.last += 1;
            let id = ScriptRunId(kept.last);
            let started = new.time.now();
            let run = Arc::new(Run {
                id,
                of: new.of,
                started,
                time: new.time.clone(),
                file: Mutex::new(OutputFile::new(new.output_folder.clone(), id.0.to_string(), &new.limits)),
                control: Control::default(),
                guarding: Guarding::new(new.guards.take(), kept.levels.clone(), id.0.into()),
                guarded_paths: Mutex::default(),
                shown: Mutex::new(Shown {
                    state: ScriptRunStateOwned::Computing,
                    at: None,
                    progress: None,
                    steps: Count::new(0),
                    output: Output::new(new.limits),
                    left_on: LeftOn::default(),
                    safe: Declared::new(core::mem::take(&mut new.safe)),
                    ended: None,
                    version: 1,
                    ticked: started,
                    wakers: Vec::new(),
                }),
            });
            kept.runs.insert(id, run.clone());
            run
        };
        let id = run.id;
        let thread = std::thread::Builder::new().name(format!("script {}", id.0));
        let others = self.0.clone();
        if let Err(error) = thread.spawn(move || work(new, &run, &others)) {
            locked(&self.0).runs.remove(&id);
            return Err(StartError::Thread(error));
        }
        Ok(Started(id))
    }

    pub(crate) fn run(&self, run: ScriptRunId) -> Option<Arc<Run>> {
        locked(&self.0).runs.get(&run).cloned()
    }

    /// Notes that the command the run of `actor` calls waits for a person's approval, or with `is_asking` false that it
    /// no longer does. Nothing for an actor without a run that goes on.
    pub fn asks(&self, actor: ActorId, is_asking: bool) {
        let run = locked(&self.0).runs.values().rev().find(|run| run.of.actor == actor).cloned();
        let Some(run) = run else { return };
        run.change(|shown| {
            let state = match core::mem::replace(&mut shown.state, ScriptRunStateOwned::Computing) {
                ScriptRunStateOwned::Calling { path } if is_asking => ScriptRunStateOwned::Asking { path },
                ScriptRunStateOwned::Asking { path } if !is_asking => ScriptRunStateOwned::Calling { path },
                other => other,
            };
            shown.state = state;
        });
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

    /// Stops every run whose calls are recorded as one of `actors`.
    pub fn stop_those_of(&self, actors: &[ActorId]) {
        for run in locked(&self.0).runs.values().filter(|run| actors.contains(&run.of.actor)) {
            run.control.stop();
        }
    }

    /// At most `limit` lines `run` printed, from `from` on.
    #[must_use]
    pub fn output(&self, run: ScriptRunId, from: Index<Line, u32>, limit: u16) -> Option<OutputPageOwned> {
        Some(locked(&self.run(run)?.shown).output.page(from, limit))
    }

    /// The file with all output of `run`, once more was printed than is kept; it goes with the run.
    #[must_use]
    pub fn output_file(&self, run: ScriptRunId) -> Option<PathBuf> {
        locked(&self.run(run)?.file).path().map(PathBuf::from)
    }

    /// Follows `run`: its state as it is, then how it goes at most five times a second, and each line.
    #[must_use]
    pub fn follow(&self, run: ScriptRunId) -> Option<Follow> {
        let run = self.run(run)?;
        Some(Follow {
            run,
            told: 0,
            quiet: None,
            next: Index::new(0),
            lines: Vec::new(),
        })
    }
}

/// The events of one run.
pub struct Follow {
    run: Arc<Run>,
    /// The version last told; 0 before the first, and no run has that version.
    told: u64,
    /// Ready once the next change may be told.
    quiet: Option<BoxFuture<'static, ()>>,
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
            // the run first: who follows it takes the lines after that as its lines
            let limit = u16::try_from(LINES_PAGE_MAX).unwrap_or(u16::MAX);
            let page = (self.told > 0).then(|| shown.output.page(self.next, limit));
            if let Some(page) = page
                && let Some(last) = page.lines.last()
            {
                self.next = Index::new(last.line.get().saturating_add(1));
                self.lines = page.lines.into_inner().into_iter().rev().map(ScriptRunEventOwned::Printed).collect();
                return Poll::Ready(self.lines.pop());
            }
            // the end is told at once
            self.quiet.take_if(|quiet| shown.ended.is_some() || quiet.as_mut().poll(cx).is_ready());
            if self.told < shown.version && self.quiet.is_none() {
                self.told = shown.version;
                let now = self.run.time.now().raw();
                let until = SessionTime::new(Nanos::new(now.saturating_add(TOLD_EVERY)));
                self.quiet = Some(self.run.time.sleep_until(until));
                return Poll::Ready(Some(ScriptRunEventOwned::Info(self.run.info(&shown))));
            }
            if shown.ended.is_some() {
                return Poll::Ready(None);
            }
            shown.wake(cx.waker());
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
    others: &'r Mutex<Kept>,
    at_end: AtEnd,
    result: Option<Result<(), Fault>>,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        let broke = || {
            let message = "the script's thread broke: this is a bug of the app".to_owned();
            Err(Fault { kind: FaultKind::Died, at: None, message })
        };
        let state = match self.result.take().unwrap_or_else(broke) {
            Ok(()) => ScriptRunStateOwned::Done,
            Err(fault) if fault.kind == FaultKind::Stopped => ScriptRunStateOwned::Stopped,
            Err(fault) => {
                let error = ScriptErrorOwned { at: fault.at, message: message(&fault.message) };
                ScriptRunStateOwned::Failed { error }
            }
        };
        self.run.finish_file();
        let now = self.run.time.now();
        // taken out: the lock of one run is never waited for while another is held
        let mut left_on = core::mem::take(&mut locked(&self.run.shown).left_on);
        if self.at_end == AtEnd::Nothing {
            left_on = LeftOn::default();
        } else {
            join_older(self.others, &self.run.of, &mut left_on);
        }
        self.run.change(|shown| {
            shown.state = state;
            shown.ended = Some(now);
            shown.left_on = left_on;
        });
    }
}

/// The work of a run's thread.
fn work(new: NewRun, run: &Arc<Run>, others: &Mutex<Kept>) {
    let NewRun { text, language, api, table, limits, at_end, cleans_up, keep, .. } = new;
    // the end is told first, then the script's connection leaves
    let _keep = keep;
    let mut ending = Ending { run, others, at_end, result: None };
    let own = Arc::new(RunHost::new(run.clone(), (api, table), (limits, cleans_up)));
    let host: Arc<dyn Host> = own.clone();
    // a language that panics is told as such, after the values are back
    let ran = catch_unwind(AssertUnwindSafe(|| language.run(&text, &host, &limits)));
    // its `on_end` did not run, so nothing else switches off what it left on: this is no choice of the settings
    let has_died = match &ran {
        Ok(ran) => matches!(ran, Err(fault) if fault.kind == FaultKind::Died),
        Err(_) => true,
    };
    let at_end = if has_died { AtEnd::PutBack } else { at_end };
    ending.at_end = at_end;
    own.clean_up(at_end);
    own.lets_go();
    // whatever the script made of it: its outputs are off, which is the first thing to know
    let lost = run.guarding.loss().map(|message| Fault { kind: FaultKind::Died, at: None, message });
    ending.result = lost.map_or_else(|| ran.ok(), |lost| Some(Err(lost)));
}
