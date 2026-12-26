//! A step run for a try, as a job of the session: the call waits for the answer of a short one, that of any other waits for
//! its caller.

use super::places::Try;
use super::room::Room;
use super::work::{Caller, Done, Outcome, Tell, WORKING, Work, broke_off};
use super::{Reply, TRYING};
use crate::process::Process;
use crate::state::Session;
use core::cell::Cell;
use futures_channel::oneshot::{self, Receiver, Sender};
use std::sync::{Arc, Weak};
use sw_actors::Refusal;
use sw_api_types::SessionSpan;
use sw_data_api::{StepsErrorOwned, TryAnswerOwned};
use sw_jobs::{Ended, Stop};
use sw_modules::Stopping;
use sw_session_api::{ChangeKind, JobId};
use wire_weaver::call::{CallError, Error};

/// The name of a try's work, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-try-step";
/// How long the call of a short try waits for its answer; one that lasts longer is a job as any other.
const AT_ONCE_WAIT_MAX: SessionSpan = SessionSpan::new(3_000_000_000);
/// Why the job failed. A job's error is read as words of the app, so those of the module are in `data.steps.tried` alone.
const FAILED: &str = "the step made nothing: `data.steps.tried` says why";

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
        let outcome = self.outcome.take().unwrap_or_else(broke_off);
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
