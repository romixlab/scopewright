//! A step run for a try, as a job of the session: the call waits for the answer of a short one, that of any other waits for
//! its caller.

use super::given::Given;
use super::options::{has, unusable};
use super::places::{Caller, Outcome, Try};
use super::room::{Over, Room, TRY_BYTES_MAX};
use super::text::said;
use super::{Reply, TRYING, entries, made};
use crate::process::Process;
use crate::state::Session;
use core::cell::Cell;
use core::ops::ControlFlow;
use eventfull_module_api::{GroupValueOwned, SettingsGroupOwned};
use eventfull_step_api::{StepInfoOwned, StepModuleDyn};
use eventfull_table_api::JobErrorOwned;
use futures_channel::oneshot::{self, Receiver, Sender};
use std::sync::{Arc, Weak};
use sw_actors::Refusal;
use sw_api_types::SessionSpan;
use sw_data::steps::{Progress, RunError, StepError};
use sw_data_api::{StepRefOwned, StepsErrorOwned, TryAnswerOwned};
use sw_jobs::{Ended, Stop};
use sw_modules::{StartedBy, StepModule, Stopping};
use sw_session_api::{ChangeKind, JobId};
use wire_weaver::call::{CallError, Error};
use ww_si::prefix::Milli;
use ww_si::units::Ratio;
use ww_si::{Fixed, Range};

/// The name of a try's work, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-try-step";
/// Most cells that a step of the app is given for an answer at once.
const AT_ONCE_CELLS_MAX: u64 = 4_096;
/// How long the call of a short try waits for its answer; one that lasts longer is a job as any other.
const AT_ONCE_WAIT_MAX: SessionSpan = SessionSpan::new(3_000_000_000);
/// Most rows a step may make in a try.
const ROWS_OUT_MAX: u64 = 1_000_000;

/// The job's phase while the program starts.
const STARTING: &str = "starting";
/// The job's phase while the step works.
const WORKING: &str = "working";
/// Why the job failed. A job's error is read as words of the app, so those of the module are in `data.steps.tried` alone.
const FAILED: &str = "the step made nothing: `data.steps.tried` says why";

/// Why a try made nothing whose work ended without an outcome.
const BROKE_OFF: &str = "the step broke off by a fault of its own, not of the table";

/// Hears how far a step is, and in which phase.
type Tell<'a> = &'a dyn Fn(Done, &'static str);

/// How much of a step's work is done, in thousandths: 0 to 1000.
type Done = Fixed<Ratio, Milli, u16, Range<0, 1000>>;

/// A step to run.
pub(super) struct Work {
    pub(super) module: StepModule,
    pub(super) info: StepInfoOwned,
    pub(super) step: StepRefOwned,
    pub(super) given: Given,
    pub(super) settings: Vec<GroupValueOwned>,
    /// How many first rows of each table are answered.
    pub(super) rows: usize,
    /// Who a program is started for.
    pub(super) by: StartedBy,
}

impl Work {
    /// Whether its answer is worth waiting for.
    fn is_short(&self) -> bool {
        !self.module.is_program && self.given.cells() <= AT_ONCE_CELLS_MAX
    }

    /// The module of the step, ready to run it: a program is started for this alone.
    fn started(&self, stopping: &Stopping, tell: Tell<'_>) -> Result<Box<dyn StepModuleDyn>, StepsErrorOwned> {
        tell(Done::bounded(0), if self.module.is_program { STARTING } else { WORKING });
        let module = self.module.start_for(self.by, Arc::clone(stopping));
        let module = module.map_err(|error| {
            if stopping() {
                StepsErrorOwned::Stopped
            } else {
                StepsErrorOwned::NotStarted { says_reason: said(&error.to_string()) }
            }
        })?;
        tell(Done::bounded(0), WORKING);
        Ok(module)
    }

    /// Runs the step, until `stopping` says to stop; `tell` hears how far it is.
    fn run(self, room: &Room, stopping: &Stopping, tell: Tell<'_>) -> Outcome {
        let module = self.started(stopping, tell)?;
        let is_too_much = Cell::new(false);
        let pace = |progress: Progress| {
            is_too_much.set(progress.rows_out > ROWS_OUT_MAX);
            if is_too_much.get() || stopping() {
                return ControlFlow::Break(());
            }
            tell(permille(progress), WORKING);
            ControlFlow::Continue(())
        };
        // the module was asked for by these, so it has them
        let groups = entries::groups(&self.module, &self.info.settings).unwrap_or_default();
        let takes = |more| room.takes(more);
        let made = sw_data::steps::run_within(&*module, &self.info, &self.given.goes_in(), self.settings, &takes, &pace);
        let made = made.map_err(|error| match room.over() {
            Some(Over::One) => too_much(&format!("{} MiB of memory", TRY_BYTES_MAX.get() >> 20)),
            // others take it
            Some(Over::All) => StepsErrorOwned::Busy,
            None if is_too_much.get() => too_much(&format!("{ROWS_OUT_MAX} rows")),
            // the call of a program that is stopped fails as one of a program that ended does
            None if stopping() => StepsErrorOwned::Stopped,
            None => refused(&error, &groups),
        })?;
        made::answer(self.step, &self.given, &made, self.rows).map_err(|error| refused(&StepError::Table(error), &groups))
    }
}

/// How much of its work the module says is done.
fn permille(progress: Progress) -> Done {
    let done = progress.done.map_or(0, |done| done.get() / 1_000).min(1_000);
    Done::try_new(u16::try_from(done).unwrap_or(1_000)).unwrap_or(Done::bounded(1_000))
}

/// Why a step made nothing that made more than `most`.
fn too_much(most: &str) -> StepsErrorOwned {
    StepsErrorOwned::Step {
        says_reason: said(&format!("it made more than {most}, the most of a try")),
    }
}

/// Why the step of the settings `groups` made nothing. A setting that the step does not have is no name a caller can use: what
/// the module calls so stays among its words.
fn refused(error: &StepError, groups: &[&SettingsGroupOwned]) -> StepsErrorOwned {
    match error {
        StepError::Run(RunError::Stopped) => StepsErrorOwned::Stopped,
        StepError::Run(RunError::Module(JobErrorOwned::Setting { group, field, reason })) if has(groups, group, field) => {
            unusable(group, field, reason)
        }
        _ => StepsErrorOwned::Step { says_reason: said(&error.to_string()) },
    }
}

/// A call that waits for the answer of its try. Dropped before it has one, its caller hung up, which stops the step.
struct Waits<'a> {
    process: &'a Process,
    session: &'a Session,
    job: JobId,
    is_waiting: bool,
}

impl Waits<'_> {
    /// The call is answered: the try is nobody's to wait for.
    fn end(mut self) {
        self.is_waiting = false;
    }
}

impl Drop for Waits<'_> {
    fn drop(&mut self) {
        if self.is_waiting {
            self.process.tries.unawaited(self.session, self.job);
            self.session.work.jobs().cancel(self.job);
        }
    }
}

/// Runs `work` for `caller` as a job of `session`. A short one is waited for and leaves no job, unless it lasts.
pub(super) async fn begin(process: &Arc<Process>, session: &Arc<Session>, caller: Caller, work: Work) -> Reply<TryAnswerOwned> {
    let is_short = work.is_short();
    let (job, over) = start(process, session, Try::new(session, caller, is_short), work)?;
    if is_short {
        return waited_for(process, session, job, over).await;
    }
    session.note(ChangeKind::Jobs);
    // one that ended meanwhile is answered with its result
    process.tries.found(session, job).map_err(CallError::Api)
}

/// The answer of the short try `job`, which is `over` once its job ended: what it came to, or that it lasts.
async fn waited_for(process: &Process, session: &Session, job: JobId, mut over: Receiver<()>) -> Reply<TryAnswerOwned> {
    let waits = Waits { process, session, job, is_waiting: true };
    let late = process.clock.sleep_until(process.clock.now() + AT_ONCE_WAIT_MAX);
    let ended = async {
        (&mut over).await.ok();
        true
    };
    let lasted = async {
        late.await;
        false
    };
    if !futures_lite::future::or(ended, lasted).await {
        if process.tries.outlasts(session, job) {
            waits.end();
            session.note(ChangeKind::Jobs);
            return process.tries.found(session, job).map_err(CallError::Api);
        }
        // it ended this moment, and its job is about to
        over.await.ok();
    }
    waits.end();
    let outcome = process.tries.take(session, job);
    session.work.jobs().forget(job);
    session.note(ChangeKind::Jobs);
    outcome.map(TryAnswerOwned::Made).map_err(CallError::Api)
}

/// Starts `work` as the job of `new`, and tells when that ended.
fn start(process: &Arc<Process>, session: &Arc<Session>, new: Try, work: Work) -> Reply<(JobId, Receiver<()>)> {
    let caller = new.caller();
    let started = session.work.jobs().start(TRYING, caller.id, WORKING);
    let Ok((job, stop)) = started else {
        return Err(CallError::Api(StepsErrorOwned::Busy));
    };
    // it takes its place under one lock and as a job that is there, so nobody's answer goes for one that does not run
    if !process.tries.enter(new.as_job(job)) {
        drop_job(session, job);
        return Err(CallError::Api(StepsErrorOwned::Busy));
    }
    // it has its place, so a stop from here on finds it: `Tries::end_those`
    if !process.actors.goes_on(caller.id) {
        process.tries.forget(session, job);
        drop_job(session, job);
        return Err(Error::denied(Refusal::Stopped.to_string()).into());
    }
    let (tells, over) = oneshot::channel();
    let (kept, task, memory) = (Arc::downgrade(process), Arc::clone(session), process.tries.memory());
    let work = move |stopping: &Stopping, tell: Tell<'_>| work.run(&Room::new(&memory, caller), stopping, tell);
    let begun = session.tasks.blocking(TASK, Box::new(move || run_as_job(&kept, &task, (job, stop, tells), work)));
    if let Err(error) = begun {
        process.tries.forget(session, job);
        drop_job(session, job);
        return Err(Error::unavailable(format!("the step did not start: {error}")).into());
    }
    Ok((job, over))
}

/// Takes `job` off the list of `session`: it never began, and nobody was told of it.
fn drop_job(session: &Session, job: JobId) {
    let mut jobs = session.work.jobs();
    jobs.end(job, Ended::Cancelled);
    jobs.forget(job);
}

/// Runs `work` as `job` of `session` and keeps what it came to, before the job is told to have ended. `tells` goes last.
fn run_as_job(
    process: &Weak<Process>,
    session: &Session,
    (job, stop, tells): (JobId, Stop, Sender<()>),
    work: impl FnOnce(&Stopping, Tell<'_>) -> Outcome,
) {
    let told = Cell::new(None);
    let tell = |done: Done, phase: &'static str| {
        if told.replace(Some((done, phase))) != Some((done, phase)) {
            session.work.jobs().progress(job, done.unbounded(), phase);
            session.note(ChangeKind::Jobs);
        }
    };
    let stopping: Stopping = Arc::new(move || stop.asked());
    let mut ending = Ending { process, session, job, outcome: None, _tells: tells };
    ending.outcome = Some(work(&stopping, &tell));
}

/// The end of a try's job. Dropped, it keeps what the try came to and ends the job, also where the step panicked: else the
/// try would run for ever and hold its place.
struct Ending<'a> {
    process: &'a Weak<Process>,
    session: &'a Session,
    job: JobId,
    /// What the try came to; `None` until its work ended.
    outcome: Option<Outcome>,
    /// Dropped after all of this: the call that waits then finds the job ended.
    _tells: Sender<()>,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        let outcome = self.outcome.take().unwrap_or_else(|| Err(StepsErrorOwned::Step { says_reason: said(BROKE_OFF) }));
        let ended = match &outcome {
            Ok(_) => Ended::Done,
            Err(StepsErrorOwned::Stopped) => Ended::Cancelled,
            Err(_) => Ended::Failed(FAILED),
        };
        if let Some(process) = self.process.upgrade() {
            process.tries.ended(self.session, self.job, outcome);
        }
        self.session.work.jobs().end(self.job, ended);
        self.session.note(ChangeKind::Jobs);
    }
}
