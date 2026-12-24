//! The session's jobs: long commands that run in the background, such as a spectrogram (TL-10) or a rate (TL-17), and
//! how far each got.
//!
//! A job is started with the command that asked for it, reports its progress as it runs, and ends done, failed or
//! cancelled. `session.jobs.list` lists the running ones and those that ended last, at most [JOBS_MAX]; a job that
//! ended makes room for a new one.

use crate::work::bounded;
use atomic_waker::AtomicWaker;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::ActorId;
use sw_session_api::{JOB_PHASE_MAX, JOBS_MAX, JobId, JobInfoOwned, JobStateOwned};
use ww_api::prelude::MaxLen;
use ww_si::Permille;

/// What begins the phase of a job that goes on after an error, which follows: an analysis script over an input that
/// is recorded tries again with more of it.
pub(crate) const FAILING: &str = "failed: ";

/// The phase of a job that goes on after `error`.
pub(crate) fn failing(error: &str) -> String {
    format!("{FAILING}{error}")
}

/// A job's flag that it is to stop, checked between its steps; it wakes a job that waits for its input ([Jobs::look_again]).
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<Asked>);

/// Whether a job was asked to stop or to look at its input again, and its task while it waits.
#[derive(Debug, Default)]
struct Asked {
    asked: AtomicBool,
    look: AtomicBool,
    task: AtomicWaker,
}

impl Stop {
    /// Whether the job is to stop.
    pub fn asked(&self) -> bool {
        self.0.asked.load(Ordering::Acquire)
    }

    pub(crate) fn ask(&self) {
        self.0.asked.store(true, Ordering::Release);
        self.0.task.wake();
    }

    fn look_again(&self) {
        self.0.look.store(true, Ordering::Release);
        self.0.task.wake();
    }

    /// Whether the job is to stop or to look at its input again; if not yet, `cx`'s task is woken once it is. One
    /// task waits at a time.
    pub(crate) fn poll_asked(&self, cx: &core::task::Context<'_>) -> bool {
        self.0.task.register(cx.waker());
        self.0.look.swap(false, Ordering::AcqRel) || self.asked()
    }
}

/// One job, and its flag to stop.
#[derive(Debug)]
struct Job {
    info: JobInfoOwned,
    stop: Stop,
}

/// The jobs of the session, running and ended, at most [JOBS_MAX].
#[derive(Debug, Default)]
pub struct Jobs {
    /// The id of the next job.
    next: u32,
    /// By id, rising.
    jobs: Vec<Job>,
}

/// Every job of the session is running: a new one waits for one to end.
#[derive(Debug)]
pub struct Busy;

impl Jobs {
    /// Starts job `path` for `actor`, in `phase`, making room by dropping the job that ended first.
    pub fn start(&mut self, path: &str, actor: ActorId, phase: &str) -> Result<(JobId, Stop), Busy> {
        if self.jobs.len() >= JOBS_MAX {
            let ended = self.jobs.iter().position(|job| job.info.state != JobStateOwned::Running).ok_or(Busy)?;
            self.jobs.remove(ended);
        }
        let id = JobId(self.next);
        self.next = self.next.wrapping_add(1);
        let stop = Stop::default();
        let info = JobInfoOwned {
            id,
            path: bounded(path),
            actor,
            done: Permille::new(0),
            phase: phase_text(phase),
            state: JobStateOwned::Running,
        };
        self.jobs.push(Job { info, stop: stop.clone() });
        Ok((id, stop))
    }

    /// The job `id`, as `session.jobs.one` gives it.
    pub fn get(&self, id: JobId) -> Option<&JobInfoOwned> {
        self.job(id).map(|job| &job.info)
    }

    /// Every job, by id.
    pub fn list(&self) -> impl Iterator<Item = &JobInfoOwned> {
        self.jobs.iter().map(|job| &job.info)
    }

    /// Notes that running job `id` got `done` of its work, in `phase`.
    pub fn progress(&mut self, id: JobId, done: Permille<u16>, phase: &str) {
        if let Some(job) = self.running(id) {
            job.info.done = done;
            job.info.phase = phase_text(phase);
        }
    }

    /// Ends running job `id`: done, failed with an error or cancelled.
    pub fn end(&mut self, id: JobId, end: Ended<'_>) {
        let Some(job) = self.running(id) else { return };
        job.info.state = match end {
            Ended::Done => {
                job.info.done = Permille::new(1000);
                JobStateOwned::Done
            }
            Ended::Failed(error) => JobStateOwned::Failed { error: bounded(error) },
            Ended::Cancelled => JobStateOwned::Cancelled,
        };
    }

    /// Takes ended job `id` off the list: what it told holds no more. A running one stays.
    pub fn forget(&mut self, id: JobId) {
        self.jobs.retain(|job| job.info.id != id || job.info.state == JobStateOwned::Running);
    }

    /// Asks job `id` to stop; `false` for a job the session doesn't know. A job that ended stays as it ended.
    pub fn cancel(&mut self, id: JobId) -> bool {
        let Some(job) = self.job(id) else { return false };
        job.stop.ask();
        true
    }

    /// Has every running job that waits for its input look whether more of it comes: a recording stopped (TL-300).
    pub fn look_again(&self) {
        for job in self.jobs.iter().filter(|job| job.info.state == JobStateOwned::Running) {
            job.stop.look_again();
        }
    }

    fn job(&self, id: JobId) -> Option<&Job> {
        self.jobs.iter().find(|job| job.info.id == id)
    }

    fn running(&mut self, id: JobId) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|job| job.info.id == id && job.info.state == JobStateOwned::Running)
    }
}

/// How a job ended.
#[derive(Clone, Copy, Debug)]
pub enum Ended<'a> {
    /// It did all its work.
    Done,
    /// It stopped on the error it names.
    Failed(&'a str),
    /// It was asked to stop and did.
    Cancelled,
}

/// `phase` cut to the length a job's phase takes.
fn phase_text(phase: &str) -> MaxLen<String, JOB_PHASE_MAX> {
    bounded(phase)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTOR: ActorId = ActorId(1);

    #[test]
    fn a_job_runs_then_ends_done_at_a_thousand_permille() {
        let mut jobs = Jobs::default();
        let (id, _) = jobs.start("session.analyses.start", ACTOR, "computing").expect("room");
        jobs.progress(id, Permille::new(250), "computing");
        assert_eq!(jobs.get(id).map(|job| job.done), Some(Permille::new(250)), "a quarter");
        jobs.end(id, Ended::Done);
        let job = jobs.get(id).expect("listed");
        assert_eq!((job.done, &job.state), (Permille::new(1000), &JobStateOwned::Done), "{job:?}");
        jobs.progress(id, Permille::new(10), "late");
        assert_eq!(jobs.get(id).map(|job| job.done), Some(Permille::new(1000)), "an ended job stays");
    }

    #[test]
    fn a_full_list_drops_the_first_ended_job_and_refuses_when_all_run() {
        let mut jobs = Jobs::default();
        let mut ids = Vec::new();
        for _ in 0..JOBS_MAX {
            ids.push(jobs.start("session.analyses.start", ACTOR, "computing").expect("room").0);
        }
        assert!(jobs.start("session.analyses.start", ACTOR, "computing").is_err(), "all run");
        jobs.end(ids[3], Ended::Cancelled);
        let (next, _) = jobs.start("session.analyses.start", ACTOR, "computing").expect("room after an end");
        assert!(jobs.get(ids[3]).is_none() && jobs.get(next).is_some(), "the ended job made room");
        assert_eq!(jobs.list().count(), JOBS_MAX, "still at most JOBS_MAX");
    }

    #[test]
    fn a_job_that_ended_is_forgotten_and_a_running_one_stays() {
        let mut jobs = Jobs::default();
        let mut start = || jobs.start("session.analyses.start", ACTOR, "computing").expect("room").0;
        let (failed, runs) = (start(), start());
        jobs.end(failed, Ended::Failed("line 3"));
        jobs.forget(failed);
        jobs.forget(runs);
        let left: Vec<JobId> = jobs.list().map(|job| job.id).collect();
        assert_eq!(left, [runs]);
    }

    #[test]
    fn cancel_asks_the_job_to_stop() {
        let mut jobs = Jobs::default();
        let (id, stop) = jobs.start("session.analyses.start", ACTOR, "computing").expect("room");
        assert!(!stop.asked(), "runs");
        assert!(jobs.cancel(id), "known");
        assert!(stop.asked(), "asked to stop");
        assert!(!jobs.cancel(JobId(99)), "unknown");
    }
}
