//! A job's task: its producer stepped to the end of the input, then closed.

use super::{Kind, Producer, drop_run, failed};
use crate::jobs::{Ended, Stop};
use crate::work::{Host, locked};
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_capture::Captures;
use sw_session_api::{ChangeKind, JobId};

/// Starts the task that runs job `job` of `actor`; a task that cannot start fails the job.
pub(super) fn spawn<H: Host, S: Send + 'static, P: Producer>(
    kind: &'static Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    captures: Captures,
    producer: P,
    (job, stop): (JobId, Stop),
) {
    let task = Arc::clone(session);
    let work = Box::pin(async move {
        run(kind, &*task, &captures, producer, (job, &stop));
        H::job_ended(&task, actor);
    });
    if let Err(error) = session.spawn(kind.task, work) {
        failed(kind, &error);
        settle(kind, &**session, job, None);
        session.work().jobs().end(job, Ended::Failed("no task started"));
    }
    session.note(ChangeKind::Jobs);
}

/// Runs the job: steps until all the input holds sealed is read or the job is asked to stop.
fn run<H: Host, S, P: Producer>(kind: &Kind<S>, session: &H, captures: &Captures, mut producer: P, (job, stop): (JobId, &Stop)) {
    let ended = loop {
        if stop.asked() {
            break Ok(false);
        }
        let stepped = match producer.step() {
            Ok(stepped) => stepped,
            // asked to stop as its store closed under it
            Err(_) if stop.asked() => break Ok(false),
            Err(error) => break Err(error),
        };
        set_written(kind, session, job, producer.written());
        session.work().jobs().progress(job, stepped.done.unbounded(), kind.phase);
        if stepped.all {
            break Ok(true);
        }
    };
    let result = producer.run();
    let written = close(kind, captures, producer, false);
    if !settle(kind, session, job, written) {
        drop_run(captures, result);
    }
    let end = match &ended {
        Ok(true) => Ended::Done,
        Ok(false) => Ended::Cancelled,
        Err(error) => {
            failed(kind, error);
            Ended::Failed(&error.to_string())
        }
    };
    session.work().jobs().end(job, end);
    session.note(ChangeKind::Jobs);
}

/// Notes that job `job` no longer runs, its run closed with `written` written: whether its result is still listed, its
/// run then the list's to drop; else the job drops it.
fn settle<H: Host, S>(kind: &Kind<S>, session: &H, job: JobId, written: Option<u64>) -> bool {
    let mut list = locked((kind.results)(session.work()));
    let entry = list.entries.iter_mut().find(|entry| entry.job == Some(job));
    entry
        .map(|entry| {
            entry.running = None;
            entry.written = written.unwrap_or(entry.written);
        })
        .is_some()
}

/// Notes what job `job` wrote so far.
fn set_written<H: Host, S>(kind: &Kind<S>, session: &H, job: JobId, written: u64) {
    let mut list = locked((kind.results)(session.work()));
    let entry = list.entries.iter_mut().find(|entry| entry.job == Some(job));
    if let Some(entry) = entry.filter(|entry| entry.written != written) {
        entry.written = written;
        drop(list);
        session.note(ChangeKind::Jobs);
    }
}

/// Closes the run of `producer`, what is still open written, and hides it when `dropped`: what it holds.
pub(super) fn close<S, P: Producer>(kind: &Kind<S>, captures: &Captures, producer: P, dropped: bool) -> Option<u64> {
    let result = producer.run();
    let closed = producer.finish();
    if dropped {
        drop_run(captures, result);
    }
    match closed {
        Ok(written) => Some(written),
        Err(error) => {
            failed(kind, &error);
            None
        }
    }
}
