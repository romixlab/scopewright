//! A job's task: its producers stepped to the end of the run they read, then closed.
//!
//! A kind that follows ([Kind::live]) goes on while that run is written: it reads what comes until the run ends, then
//! shows its results over what the run covers.

use super::{Kind, Producer, Stepped, drop_run, failed, span};
use crate::jobs::{Ended, Stop};
use crate::work::{Host, locked};
use eventfull_core::ClockSpan;
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TrackRef};
use sw_capture::Captures;
use sw_session_api::{ChangeKind, JobId};
use ww_si::Millis;

/// How long a job that read all of a run still written waits before it looks again.
const LIVE_EVERY: Millis<u32> = Millis::new(100);

/// A job and the results it writes.
pub(super) struct Job<P> {
    pub(super) id: JobId,
    /// The job's flag to stop: every result with it, each keeping what it holds.
    pub(super) stop: Stop,
    /// The track of the run its producers read.
    pub(super) input: TrackRef,
    pub(super) parts: Vec<Part<P>>,
}

/// One result of a job.
pub(super) struct Part<P> {
    pub(super) producer: P,
    /// Its own flag to stop, once its result is dropped or replaced: the job goes on with the others.
    pub(super) stop: Stop,
    /// Where it shows, for a result over its input's run whole; `None` for one over a span alone (TL-255).
    pub(super) whole: Option<Option<ClockSpan>>,
}

/// Starts the task that runs `job` of `actor`; a task that cannot start fails the job.
pub(super) fn spawn<H: Host, S: Send + 'static, P: Producer>(
    kind: &'static Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    captures: Captures,
    job: Job<P>,
) {
    let task = Arc::clone(session);
    let id = job.id;
    let results: Vec<RunId> = job.parts.iter().map(|part| part.producer.run()).collect();
    let work = Box::pin(async move {
        run(kind, &*task, &captures, job).await;
        H::job_ended(&task, actor);
    });
    if let Err(error) = session.spawn(kind.task, work) {
        failed(kind, &error);
        for result in results {
            settle(kind, &**session, result, None);
        }
        session.work().jobs().end(id, Ended::Failed("no task started"));
    }
    session.note(ChangeKind::Jobs);
}

/// Runs `job` to its end, closes its producers and says how it ended.
async fn run<H: Host, S, P: Producer>(kind: &Kind<S>, session: &H, captures: &Captures, mut job: Job<P>) {
    let ended = steps(kind, session, captures, &mut job).await;
    if kind.live && ended == Ok(true) {
        show_whole(kind, captures, &mut job);
    }
    for part in job.parts {
        end(kind, session, captures, part);
    }
    let how = match &ended {
        Ok(true) => Ended::Done,
        Ok(false) => Ended::Cancelled,
        Err(error) => Ended::Failed(error),
    };
    session.work().jobs().end(job.id, how);
    session.note(ChangeKind::Jobs);
}

/// What a job does after a round of its producers.
enum After {
    /// All of the input is read.
    Done,
    /// The input is still recorded and has nothing new yet.
    Wait,
    /// There is more to read.
    More,
}

/// Steps `job`'s producers until all the input holds sealed is read, and the input's run ended for a kind that follows:
/// `true`; `false` once the job is asked to stop.
async fn steps<H: Host, S, P: Producer>(kind: &Kind<S>, session: &H, captures: &Captures, job: &mut Job<P>) -> Result<bool, String> {
    let mut before = None;
    loop {
        end_stopped(kind, session, captures, job);
        if job.stop.asked() || job.parts.is_empty() {
            return Ok(false);
        }
        // read before the step: what a run that ended held is then sealed, and this step reads it all
        let grows = grows(kind, session, captures, job.input.run);
        let Some(stepped) = round(kind, session, job)? else { continue };
        session.work().jobs().progress(job.id, stepped.done.unbounded(), kind.phase);
        let stuck = before.replace(stepped.read) == Some(stepped.read);
        match after(grows, (stepped.all, stuck))? {
            After::Done => return Ok(true),
            After::Wait => session.wait(LIVE_EVERY).await,
            After::More => {}
        }
    }
}

/// What follows a round that read `all` the input holds, or that got no further than the one before (`stuck`), over a
/// run that `grows` still or not.
///
/// # Errors
///
/// When the input of a run that ended has more, yet does not read on.
fn after(grows: bool, (all, stuck): (bool, bool)) -> Result<After, String> {
    match (grows, all, stuck) {
        (false, true, _) => Ok(After::Done),
        (false, false, true) => Err("the input does not read past a damaged part".to_owned()),
        (true, true, _) | (true, false, true) => Ok(After::Wait),
        (_, false, false) => Ok(After::More),
    }
}

/// Closes the parts of `job` asked to stop alone, and takes them off it.
fn end_stopped<H: Host, S, P: Producer>(kind: &Kind<S>, session: &H, captures: &Captures, job: &mut Job<P>) {
    let stopped: Vec<Part<P>> = job.parts.extract_if(.., |part| part.stop.asked()).collect();
    for part in stopped {
        end(kind, session, captures, part);
    }
}

/// Whether `kind` follows run `run` and it is still recorded: written, and no recording on it stopped.
fn grows<H: Host, S>(kind: &Kind<S>, session: &H, captures: &Captures, run: RunId) -> bool {
    kind.live && captures.store().is_written(run) && session.tapes().run(run).is_none_or(|(_, run)| run.end().is_none())
}

/// One step of each of `job`'s producers: how far the one behind the others got; `None` when one was asked to stop as it
/// stepped, its store closed under it.
fn round<H: Host, S, P: Producer>(kind: &Kind<S>, session: &H, job: &mut Job<P>) -> Result<Option<Stepped>, String> {
    let mut least: Option<Stepped> = None;
    for part in &mut job.parts {
        let stepped = match part.producer.step() {
            Ok(stepped) => stepped,
            Err(_) if part.stop.asked() || job.stop.asked() => return Ok(None),
            Err(error) => {
                failed(kind, &error);
                return Err(error.to_string());
            }
        };
        set_written(kind, session, (part.producer.run(), part.producer.written()));
        least = Some(least.map_or(stepped, |least| least.behind(stepped)));
    }
    Ok(least)
}

/// Shows the results of `job` over what its input's run covers now that it ended, where they show elsewhere: a result
/// begun while the run was recorded shows with no end.
fn show_whole<S, P: Producer>(kind: &Kind<S>, captures: &Captures, job: &mut Job<P>) {
    let covered = span::covered(captures, job.input);
    if covered.is_empty() {
        return;
    }
    for part in &mut job.parts {
        let elsewhere = part.whole.is_some_and(|shown| shown.as_slice() != covered.as_slice());
        if elsewhere && let Err(error) = part.producer.show_over(&covered) {
            failed(kind, &error);
        }
    }
}

/// Closes the run of `part`, which its job is done with, and drops it when its result is no longer listed.
fn end<H: Host, S, P: Producer>(kind: &Kind<S>, session: &H, captures: &Captures, part: Part<P>) {
    let result = part.producer.run();
    let written = close(kind, captures, part.producer, false);
    if !settle(kind, session, result, written) {
        drop_run(captures, result);
    }
}

/// Notes that no job writes run `result` any more, closed with `written` written: whether its result is still listed,
/// its run then the list's to drop; else the job drops it.
fn settle<H: Host, S>(kind: &Kind<S>, session: &H, result: RunId, written: Option<u64>) -> bool {
    let mut list = locked((kind.results)(session.work()));
    let entry = list.entries.iter_mut().find(|entry| entry.output.run == result);
    entry
        .map(|entry| {
            entry.running = None;
            entry.written = written.unwrap_or(entry.written);
        })
        .is_some()
}

/// Notes that run `result` holds `written` so far.
fn set_written<H: Host, S>(kind: &Kind<S>, session: &H, (result, written): (RunId, u64)) {
    let mut list = locked((kind.results)(session.work()));
    let entry = list.entries.iter_mut().find(|entry| entry.output.run == result);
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
