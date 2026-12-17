//! The session's jobs: long commands that run in the background, such as a spectrogram (TL-10), and how far each got.
//!
//! A job is started with the command that asked for it, reports its progress as it runs, and ends done, failed or
//! cancelled. `session.jobs` lists the running ones and those that ended last, at most [JOBS_MAX]; a job that ended
//! makes room for a new one.
#![cfg_attr(
    target_arch = "wasm32",
    expect(
        dead_code,
        reason = "the browser starts no job: its spectrograms need sound tracks read from the store"
    )
)]

use crate::calls::cut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::ActorId;
use sw_session_api::{JOB_ERROR_MAX, JOB_PATH_MAX, JOB_PHASE_MAX, JOBS_MAX, JobId, JobInfoOwned, JobStateOwned};
use ww_api::prelude::MaxLen;
use ww_si::Permille;

/// A job's flag that it is to stop, checked between its steps.
#[derive(Clone, Debug, Default)]
pub(crate) struct Stop(Arc<AtomicBool>);

impl Stop {
    /// Whether the job is to stop.
    pub(crate) fn asked(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub(crate) fn ask(&self) {
        self.0.store(true, Ordering::Relaxed);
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
pub(crate) struct Jobs {
    /// The id of the next job.
    next: u32,
    /// By id, rising.
    jobs: Vec<Job>,
}

/// Every job of the session is running: a new one waits for one to end.
#[derive(Debug)]
pub(crate) struct Busy;

impl Jobs {
    /// Starts job `path` for `actor`, in `phase`, making room by dropping the job that ended first.
    pub(crate) fn start(&mut self, path: &str, actor: ActorId, phase: &str) -> Result<(JobId, Stop), Busy> {
        if self.jobs.len() >= JOBS_MAX {
            let ended = self.jobs.iter().position(|job| job.info.state != JobStateOwned::Running).ok_or(Busy)?;
            self.jobs.remove(ended);
        }
        let id = JobId(self.next);
        self.next = self.next.wrapping_add(1);
        let stop = Stop::default();
        let info = JobInfoOwned {
            id,
            path: MaxLen::new(cut(path, JOB_PATH_MAX).to_owned()).expect("cut to JOB_PATH_MAX"),
            actor,
            done: Permille::new(0),
            phase: phase_text(phase),
            state: JobStateOwned::Running,
        };
        self.jobs.push(Job { info, stop: stop.clone() });
        Ok((id, stop))
    }

    /// The job `id`, as `session.job` gives it.
    pub(crate) fn get(&self, id: JobId) -> Option<&JobInfoOwned> {
        self.job(id).map(|job| &job.info)
    }

    /// Every job, by id.
    pub(crate) fn list(&self) -> impl Iterator<Item = &JobInfoOwned> {
        self.jobs.iter().map(|job| &job.info)
    }

    /// Notes that running job `id` got `done` of its work, in `phase`.
    pub(crate) fn progress(&mut self, id: JobId, done: Permille<u16>, phase: &str) {
        if let Some(job) = self.running(id) {
            job.info.done = done;
            job.info.phase = phase_text(phase);
        }
    }

    /// Ends running job `id`: done, failed with an error or cancelled.
    pub(crate) fn end(&mut self, id: JobId, end: Ended<'_>) {
        let Some(job) = self.running(id) else { return };
        job.info.state = match end {
            Ended::Done => {
                job.info.done = Permille::new(1000);
                JobStateOwned::Done
            }
            Ended::Failed(error) => JobStateOwned::Failed {
                error: MaxLen::new(cut(error, JOB_ERROR_MAX).to_owned()).expect("cut to JOB_ERROR_MAX"),
            },
            Ended::Cancelled => JobStateOwned::Cancelled,
        };
    }

    /// Asks job `id` to stop; `false` for a job the session doesn't know. A job that ended stays as it ended.
    pub(crate) fn cancel(&mut self, id: JobId) -> bool {
        let Some(job) = self.job(id) else { return false };
        job.stop.ask();
        true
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
pub(crate) enum Ended<'a> {
    Done,
    Failed(&'a str),
    Cancelled,
}

/// `phase` cut to the length a job's phase takes.
fn phase_text(phase: &str) -> MaxLen<String, JOB_PHASE_MAX> {
    MaxLen::new(cut(phase, JOB_PHASE_MAX).to_owned()).expect("cut to JOB_PHASE_MAX")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTOR: ActorId = ActorId(1);

    #[test]
    fn a_job_runs_then_ends_done_at_a_thousand_permille() {
        let mut jobs = Jobs::default();
        let (id, _) = jobs.start("session.spectrogram", ACTOR, "computing").expect("room");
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
            ids.push(jobs.start("session.spectrogram", ACTOR, "computing").expect("room").0);
        }
        assert!(jobs.start("session.spectrogram", ACTOR, "computing").is_err(), "all run");
        jobs.end(ids[3], Ended::Cancelled);
        let (next, _) = jobs.start("session.spectrogram", ACTOR, "computing").expect("room after an end");
        assert!(jobs.get(ids[3]).is_none() && jobs.get(next).is_some(), "the ended job made room");
        assert_eq!(jobs.list().count(), JOBS_MAX, "still at most JOBS_MAX");
    }

    #[test]
    fn cancel_asks_the_job_to_stop() {
        let mut jobs = Jobs::default();
        let (id, stop) = jobs.start("session.spectrogram", ACTOR, "computing").expect("room");
        assert!(!stop.asked(), "runs");
        assert!(jobs.cancel(id), "known");
        assert!(stop.asked(), "asked to stop");
        assert!(!jobs.cancel(JobId(99)), "unknown");
    }
}
