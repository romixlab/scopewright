//! A step run for a try: at once where it is short, else as a job of the session, whose answer waits for its caller.

use super::given::Given;
use super::options::{has, unusable};
use super::text::said;
use super::{Reply, TRYING, entries, made};
use crate::process::Process;
use crate::state::Session;
use core::cell::Cell;
use core::ops::ControlFlow;
use eventfull_module_api::{GroupValueOwned, SettingsGroupOwned};
use eventfull_step_api::StepInfoOwned;
use eventfull_table_api::JobErrorOwned;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind};
use sw_data::steps::{Progress, RunError, StepError};
use sw_data_api::{StepRefOwned, StepsErrorOwned, TryAnswerOwned, TryResultOwned};
use sw_jobs::{Ended, Stop};
use sw_modules::{StartedBy, StepModule, Stopping};
use sw_session_api::{ChangeKind, JobId};
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};
use ww_si::Permille;

/// The name of a try's work, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-try-step";
/// Most cells that a step of the app is given for an answer at once.
const AT_ONCE_CELLS_MAX: u64 = 4_096;
/// Most rows a step may make in a try.
const ROWS_OUT_MAX: u64 = 1_000_000;
/// Most tries running or kept in the process. The one that ended first makes room.
const TRIES_MAX: usize = 16;

/// The job's phase while the program starts.
const STARTING: &str = "starting";
/// The job's phase while the step works.
const WORKING: &str = "working";
/// Why the job failed. A job's error is read as words of the app, so those of the module are in `data.steps.tried` alone.
const FAILED: &str = "the step made nothing: `data.steps.tried` says why";

/// Why a try made nothing whose work ended without an outcome.
const BROKE_OFF: &str = "the step broke off by a fault of its own, not of the table";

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

/// What a try came to.
type Outcome = Result<TryResultOwned, StepsErrorOwned>;

impl Work {
    /// Whether its answer is worth waiting for.
    fn is_short(&self) -> bool {
        !self.module.is_program && self.given.cells() <= AT_ONCE_CELLS_MAX
    }

    /// Runs the step, until `stopping` says to stop; `tell` hears how far it is.
    fn run(self, stopping: &Stopping, tell: &dyn Fn(Permille<u16>, &'static str)) -> Outcome {
        tell(Permille::new(0), if self.module.is_program { STARTING } else { WORKING });
        let module = self.module.start_for(self.by, Arc::clone(stopping));
        let module = module.map_err(|error| {
            if stopping() {
                StepsErrorOwned::Stopped
            } else {
                StepsErrorOwned::NotStarted { says_reason: said(&error.to_string()) }
            }
        })?;
        tell(Permille::new(0), WORKING);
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
        let made = sw_data::steps::run(&*module, &self.info, &self.given.goes_in(), self.settings, &pace);
        let made = made.map_err(|error| {
            if is_too_much.get() {
                StepsErrorOwned::Step {
                    says_reason: said(&format!("it made more than {ROWS_OUT_MAX} rows, the most of a try")),
                }
            } else if stopping() {
                // the call of a program that is stopped fails as one of a program that ended does
                StepsErrorOwned::Stopped
            } else {
                refused(&error, &groups)
            }
        })?;
        made::answer(self.step, &self.given, &made, self.rows).map_err(|error| refused(&StepError::Table(error), &groups))
    }
}

/// How much of its work the module says is done.
fn permille(progress: Progress) -> Permille<u16> {
    let done = progress.done.map_or(0, |done| done.get() / 1_000).min(1_000);
    Permille::new(u16::try_from(done).unwrap_or(1_000))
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

/// Whether the call that waits for an answer is gone: a caller that hangs up stops the step.
struct Waits(Arc<AtomicBool>);

impl Drop for Waits {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Runs `work` for `actor`: a short one is answered, any other is a job of `session`.
pub(super) async fn begin(process: &Arc<Process>, session: &Arc<Session>, actor: ActorId, work: Work) -> Reply<TryAnswerOwned> {
    if work.is_short() {
        let is_gone = Arc::new(AtomicBool::new(false));
        let waits = Waits(Arc::clone(&is_gone));
        let stopping: Stopping = Arc::new(move || is_gone.load(Ordering::Acquire));
        let ran = sw_session_host::host::blocking(&*session.tasks, TASK, move || work.run(&stopping, &|_, _| {})).await;
        drop(waits);
        return ran?.map(TryAnswerOwned::Made).map_err(CallError::Api);
    }
    let job = start(process, session, actor, work)?;
    // one that ended meanwhile is answered with its result
    process.tries.found(session, job).map_err(CallError::Api)
}

/// Starts `work` as a job.
fn start(process: &Arc<Process>, session: &Arc<Session>, actor: ActorId, work: Work) -> Reply<JobId> {
    let busy = || CallError::Api(StepsErrorOwned::Busy);
    if !process.tries.makes_room() {
        return Err(busy());
    }
    let Ok((job, stop)) = session.work.jobs().start(TRYING, actor, WORKING) else {
        return Err(busy());
    };
    process.tries.add(Try { session: Arc::downgrade(session), job, actor, outcome: None });
    let (kept, task) = (Arc::downgrade(process), Arc::clone(session));
    let begun = session.tasks.blocking(TASK, Box::new(move || run_as_job(&kept, &task, (job, stop), work)));
    if let Err(error) = begun {
        session.work.jobs().end(job, Ended::Failed("no task started"));
        session.note(ChangeKind::Jobs);
        process.tries.forget(session, job);
        return Err(Error::unavailable(format!("the step did not start: {error}")).into());
    }
    session.note(ChangeKind::Jobs);
    Ok(job)
}

/// Runs `work` as `job` of `session` and keeps what it came to, before the job is told to have ended.
fn run_as_job(process: &Weak<Process>, session: &Session, (job, stop): (JobId, Stop), work: Work) {
    let told = Cell::new(None);
    let tell = |done: Permille<u16>, phase: &'static str| {
        if told.replace(Some((done, phase))) != Some((done, phase)) {
            session.work.jobs().progress(job, done, phase);
            session.note(ChangeKind::Jobs);
        }
    };
    let stopping: Stopping = Arc::new(move || stop.asked());
    let mut ending = Ending { process, session, job, outcome: None };
    ending.outcome = Some(work.run(&stopping, &tell));
}

/// The end of a try's job. Dropped, it keeps what the try came to and ends the job, also where the step panicked: else the
/// try would run for ever and hold its place.
struct Ending<'a> {
    process: &'a Weak<Process>,
    session: &'a Session,
    job: JobId,
    /// What the try came to; `None` until its work ended.
    outcome: Option<Outcome>,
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

/// A try that runs or ran as a job.
struct Try {
    session: Weak<Session>,
    job: JobId,
    actor: ActorId,
    /// What it came to, once it ended.
    outcome: Option<Outcome>,
}

impl Try {
    fn is(&self, session: &Session, job: JobId) -> bool {
        self.job == job && core::ptr::eq(self.session.as_ptr(), session)
    }
}

/// The tries of the process that ran as jobs: of those that ended, the one that did first stands first. Their answers are
/// here alone: none is in the project.
#[derive(Default)]
pub(crate) struct Tries {
    all: Mutex<VecDeque<Try>>,
}

impl Tries {
    /// Makes room for one more; `false` while as many run as there may be.
    fn makes_room(&self) -> bool {
        let mut all = locked(&self.all);
        all.retain(|one| one.session.strong_count() > 0);
        while all.len() >= TRIES_MAX {
            let Some(ended) = all.iter().position(|one| one.outcome.is_some()) else {
                return false;
            };
            all.remove(ended);
        }
        true
    }

    fn add(&self, new: Try) {
        locked(&self.all).push_back(new);
    }

    fn forget(&self, session: &Session, job: JobId) {
        locked(&self.all).retain(|one| !one.is(session, job));
    }

    fn ended(&self, session: &Session, job: JobId, outcome: Outcome) {
        let mut all = locked(&self.all);
        let at = all.iter().position(|one| one.is(session, job));
        if let Some(one) = at.and_then(|at| all.remove(at)) {
            // behind those that ended before it, which make room first
            all.push_back(Try { outcome: Some(outcome), ..one });
        }
    }

    /// Where the try `job` of `session` stands.
    fn found(&self, session: &Session, job: JobId) -> Result<TryAnswerOwned, StepsErrorOwned> {
        let outcome = locked(&self.all).iter().find(|one| one.is(session, job)).map(|one| one.outcome.clone());
        match outcome {
            None => Err(StepsErrorOwned::UnknownTry),
            Some(Some(outcome)) => outcome.map(TryAnswerOwned::Made),
            Some(None) => {
                let done = session.work.jobs().get(job).map_or(Permille::new(0), |job| job.done);
                Ok(TryAnswerOwned::Working { job, done })
            }
        }
    }

    /// Where the try `job` of `session` stands, for `me`: a person, or who started it. To anyone else there is none.
    pub(super) fn answer(&self, session: &Session, job: JobId, me: &ActorInfoOwned) -> Result<TryAnswerOwned, StepsErrorOwned> {
        let is_theirs = locked(&self.all).iter().any(|one| one.is(session, job) && one.actor == me.id);
        if is_theirs || me.kind == ActorKind::Person {
            self.found(session, job)
        } else {
            Err(StepsErrorOwned::UnknownTry)
        }
    }
}
