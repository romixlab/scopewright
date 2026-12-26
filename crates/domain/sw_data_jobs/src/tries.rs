//! Work on tables run as a job of a session whose answer is kept for its caller: the call waits for the answer of a short
//! one, that of any other waits for its caller.

use crate::places::{Came, JobSession, Stands, Tries, Try};
use core::cell::Cell;
use core::fmt;
use core::future::Future;
use futures_channel::oneshot::{self, Receiver, Sender};
use std::io;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_jobs::{Ended, Stop};
use sw_modules::Stopping;
use sw_session_api::{ChangeKind, JobId};
use sw_step_tries::{Caller, Done, Tell, WORKING};

/// Work to begin as a job.
pub struct NewTry<'a> {
    /// The command it is listed as.
    pub command: &'a str,
    /// The name of its thread's work.
    pub task: &'static str,
    /// Who began it.
    pub caller: Caller,
    /// Whether that one's work may go on, asked once it has its place.
    pub goes_on: &'a (dyn Fn(ActorId) -> bool + Sync),
}

/// Why a try did not begin.
#[derive(Debug)]
pub enum NotBegun {
    /// As many jobs or tries run as may.
    Busy,
    /// Its caller was stopped, or left.
    Stopped,
    /// No thread could be started for it.
    Thread(io::Error),
}

impl fmt::Display for NotBegun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("too much runs now: ask again once a job ended"),
            Self::Stopped => f.write_str("its caller was stopped"),
            Self::Thread(error) => write!(f, "the step did not start: {error}"),
        }
    }
}

impl core::error::Error for NotBegun {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Thread(error) => Some(error),
            Self::Busy | Self::Stopped => None,
        }
    }
}

/// A call that waits for the answer of its try. Dropped before it has one, its caller hung up, which stops the work.
struct Waits<'a, S: JobSession, T: Came> {
    tries: &'a Tries<S, T>,
    session: &'a S,
    job: JobId,
    is_waiting: bool,
}

impl<S: JobSession, T: Came> Waits<'_, S, T> {
    /// The call is answered: the try is nobody's to wait for.
    fn end(mut self) {
        self.is_waiting = false;
    }
}

impl<S: JobSession, T: Came> Drop for Waits<'_, S, T> {
    fn drop(&mut self) {
        if self.is_waiting {
            self.tries.unawaited(self.session, self.job);
            self.session.work().jobs().cancel(self.job);
        }
    }
}

impl<S: JobSession, T: Came> Tries<S, T> {
    /// Runs `work` as the job `new` of `session` and answers where it stands.
    ///
    /// # Errors
    ///
    /// [NotBegun].
    pub fn begin(
        self: &Arc<Self>,
        session: &Arc<S>,
        new: &NewTry<'_>,
        work: impl FnOnce(&Stopping, Tell<'_>) -> T + Send + 'static,
    ) -> Result<Stands<T>, NotBegun> {
        let job = self.begin_job(session, new, work)?;
        // one that ended meanwhile is answered with its result
        Ok(self.stands(session, job))
    }

    /// [Self::begin] for a command that answers its job alone.
    ///
    /// # Errors
    ///
    /// [NotBegun].
    pub fn begin_job(
        self: &Arc<Self>,
        session: &Arc<S>,
        new: &NewTry<'_>,
        work: impl FnOnce(&Stopping, Tell<'_>) -> T + Send + 'static,
    ) -> Result<JobId, NotBegun> {
        let (job, _over) = self.start(session, new, false, work)?;
        session.note(ChangeKind::Jobs);
        Ok(job)
    }

    /// [Self::begin] for work that is short: it is waited for and leaves no job, unless it lasts until `late`.
    ///
    /// # Errors
    ///
    /// [NotBegun].
    pub async fn begin_short(
        self: &Arc<Self>,
        session: &Arc<S>,
        new: &NewTry<'_>,
        late: impl Future<Output = ()>,
        work: impl FnOnce(&Stopping, Tell<'_>) -> T + Send + 'static,
    ) -> Result<Stands<T>, NotBegun> {
        let (job, over) = self.start(session, new, true, work)?;
        Ok(self.waited_for(session, job, over, late).await)
    }

    /// Where the try `job` stands that this call began.
    fn stands(&self, session: &S, job: JobId) -> Stands<T> {
        self.found(session, job).unwrap_or_else(|| Stands::Came(T::broke_off()))
    }

    /// The answer of the short try `job`, which is `over` once its job ended: what it came to, or that it lasts.
    async fn waited_for(&self, session: &S, job: JobId, mut over: Receiver<()>, late: impl Future<Output = ()>) -> Stands<T> {
        let waits = Waits { tries: self, session, job, is_waiting: true };
        let ended = async {
            (&mut over).await.ok();
            true
        };
        let lasted = async {
            late.await;
            false
        };
        if !futures_lite::future::or(ended, lasted).await {
            if self.outlasts(session, job) {
                waits.end();
                session.note(ChangeKind::Jobs);
                return self.stands(session, job);
            }
            // it ended this moment, and its job is about to
            over.await.ok();
        }
        waits.end();
        let outcome = self.take(session, job);
        session.work().jobs().forget(job);
        session.note(ChangeKind::Jobs);
        Stands::Came(outcome.unwrap_or_else(T::broke_off))
    }

    /// Starts `work` as the job `new`, and tells when that ended.
    fn start(
        self: &Arc<Self>,
        session: &Arc<S>,
        new: &NewTry<'_>,
        is_awaited: bool,
        work: impl FnOnce(&Stopping, Tell<'_>) -> T + Send + 'static,
    ) -> Result<(JobId, Receiver<()>), NotBegun> {
        let started = session.work().jobs().start(new.command, new.caller.id, WORKING);
        let (job, stop) = started.map_err(|_busy| NotBegun::Busy)?;
        // it takes its place under one lock and as a job that is there, so nobody's answer goes for one that does not run
        if !self.enter(Try::new(session, new.caller, is_awaited).as_job(job)) {
            drop_job(&**session, job);
            return Err(NotBegun::Busy);
        }
        // it has its place, so a stop from here on finds it: `Tries::end_those`
        if !(new.goes_on)(new.caller.id) {
            self.forget(session, job);
            drop_job(&**session, job);
            return Err(NotBegun::Stopped);
        }
        let (tells, over) = oneshot::channel();
        let (kept, own) = (Arc::clone(self), Arc::clone(session));
        let run = move || run_as_job(&kept, &*own, (job, stop, tells), work);
        if let Err(error) = session.tasks().blocking(new.task, Box::new(run)) {
            self.forget(session, job);
            drop_job(&**session, job);
            return Err(NotBegun::Thread(error));
        }
        Ok((job, over))
    }
}

/// Takes `job` off the list of `session`: it never began, and nobody was told of it.
fn drop_job(session: &impl JobSession, job: JobId) {
    let mut jobs = session.work().jobs();
    jobs.end(job, Ended::Cancelled);
    jobs.forget(job);
}

/// Runs `work` as `job` of `session` and keeps what it came to, before the job is told to have ended. `tells` goes last.
fn run_as_job<S: JobSession, T: Came>(
    tries: &Tries<S, T>,
    session: &S,
    (job, stop, tells): (JobId, Stop, Sender<()>),
    work: impl FnOnce(&Stopping, Tell<'_>) -> T,
) {
    let told = Cell::new(None);
    let tell = |done: Done, phase: &'static str| {
        if told.replace(Some((done, phase))) != Some((done, phase)) {
            session.work().jobs().progress(job, done.unbounded(), phase);
            session.note(ChangeKind::Jobs);
        }
    };
    let stopping: Stopping = Arc::new(move || stop.asked());
    let mut ending = Ending { tries, session, job, outcome: None, _tells: tells };
    ending.outcome = Some(work(&stopping, &tell));
}

/// The end of a try's job. Dropped, it keeps what the try came to and ends the job, also where the work panicked: else the
/// try would run for ever and hold its place.
struct Ending<'a, S: JobSession, T: Came> {
    tries: &'a Tries<S, T>,
    session: &'a S,
    job: JobId,
    /// What the try came to; `None` until its work ended.
    outcome: Option<T>,
    /// Dropped after all of this: the call that waits then finds the job ended.
    _tells: Sender<()>,
}

impl<S: JobSession, T: Came> Drop for Ending<'_, S, T> {
    fn drop(&mut self) {
        let outcome = self.outcome.take().unwrap_or_else(T::broke_off);
        let ended = outcome.ended();
        self.tries.ended(self.session, self.job, outcome);
        self.session.work().jobs().end(self.job, ended);
        self.session.note(ChangeKind::Jobs);
    }
}
