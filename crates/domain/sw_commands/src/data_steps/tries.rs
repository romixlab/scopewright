//! A step run for a try: at once where it is short, else as a job of the session, whose answer waits for its caller.

use super::given::Given;
use super::options::{has, unusable};
use super::places::{Caller, Outcome, Try};
use super::text::said;
use super::{Reply, TRYING, entries, made};
use crate::process::Process;
use crate::state::Session;
use core::cell::Cell;
use core::ops::ControlFlow;
use eventfull_module_api::{GroupValueOwned, SettingsGroupOwned};
use eventfull_step_api::StepInfoOwned;
use eventfull_table_api::JobErrorOwned;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use sw_actors::Refusal;
use sw_data::steps::{Progress, RunError, StepError};
use sw_data_api::{StepRefOwned, StepsErrorOwned, TryAnswerOwned};
use sw_jobs::{Ended, Stop};
use sw_modules::{StartedBy, StepModule, Stopping};
use sw_session_api::{ChangeKind, JobId};
use wire_weaver::call::{CallError, Error};
use ww_si::Permille;

/// The name of a try's work, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-try-step";
/// Most cells that a step of the app is given for an answer at once.
const AT_ONCE_CELLS_MAX: u64 = 4_096;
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

/// Runs `work` for `caller`: a short one is answered, any other is a job of `session`.
pub(super) async fn begin(process: &Arc<Process>, session: &Arc<Session>, caller: Caller, work: Work) -> Reply<TryAnswerOwned> {
    if work.is_short() {
        let is_gone = Arc::new(AtomicBool::new(false));
        let waits = Waits(Arc::clone(&is_gone));
        let stopping: Stopping = Arc::new(move || is_gone.load(Ordering::Acquire));
        let ran = sw_session_host::host::blocking(&*session.tasks, TASK, move || work.run(&stopping, &|_, _| {})).await;
        drop(waits);
        return ran?.map(TryAnswerOwned::Made).map_err(CallError::Api);
    }
    let job = start(process, session, caller, work)?;
    // one that ended meanwhile is answered with its result
    process.tries.found(session, job).map_err(CallError::Api)
}

/// Starts `work` as a job.
fn start(process: &Arc<Process>, session: &Arc<Session>, caller: Caller, work: Work) -> Reply<JobId> {
    let started = session.work.jobs().start(TRYING, caller.id, WORKING);
    let Ok((job, stop)) = started else {
        return Err(CallError::Api(StepsErrorOwned::Busy));
    };
    // it takes its place under one lock and as a job that is there, so nobody's answer goes for one that does not run
    if !process.tries.enter(Try::new(session, job, caller)) {
        drop_job(session, job);
        return Err(CallError::Api(StepsErrorOwned::Busy));
    }
    // it has its place, so a stop from here on finds it: `Tries::end_those`
    if !process.actors.goes_on(caller.id) {
        process.tries.forget(session, job);
        drop_job(session, job);
        return Err(Error::denied(Refusal::Stopped.to_string()).into());
    }
    let (kept, task) = (Arc::downgrade(process), Arc::clone(session));
    let begun = session.tasks.blocking(TASK, Box::new(move || run_as_job(&kept, &task, (job, stop), work)));
    if let Err(error) = begun {
        process.tries.forget(session, job);
        drop_job(session, job);
        return Err(Error::unavailable(format!("the step did not start: {error}")).into());
    }
    session.note(ChangeKind::Jobs);
    Ok(job)
}

/// Takes `job` off the list of `session`: it never began, and nobody was told of it.
fn drop_job(session: &Session, job: JobId) {
    let mut jobs = session.work.jobs();
    jobs.end(job, Ended::Cancelled);
    jobs.forget(job);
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
