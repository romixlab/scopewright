//! A job's task: its producers stepped to the end of the run they read, then closed.
//!
//! A job goes on while that run is recorded: it reads what comes until the run ends, then shows its results over what
//! the run covers (TL-300). One over a span ends once the run holds the span. An operator of two tracks reads as far as
//! both reach, and waits for the second while that is still written (TL-283).

use super::added::Added;
use super::growth::Growth;
use super::replace::{let_go, set_written, settle};
use super::{Kind, Producer, Stepped, discard, failed, runs_over, span};
use crate::jobs::{Ended, Stop};
use crate::work::Host;
use eventfull_core::ClockSpan;
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TrackRef};
use sw_capture::{Captures, Tick};
use sw_session_api::{ChangeKind, JobId};

/// The phase of a job that read all of a run still recorded and waits for more of it.
const FOLLOWING: &str = "following live";

/// A job and the results it writes.
pub(super) struct Job<P> {
    pub(super) id: JobId,
    /// The job's flag to stop: every result with it, each keeping what it holds.
    pub(super) stop: Stop,
    /// The track of the run its producers read.
    pub(super) input: TrackRef,
    pub(super) parts: Vec<Part<P>>,
}

impl<P> Job<P> {
    /// Its flag to stop and those of its results alone.
    fn stops(&self) -> Vec<Stop> {
        core::iter::once(&self.stop).chain(self.parts.iter().map(|part| &part.stop)).cloned().collect()
    }
}

impl<P: Producer> Job<P> {
    /// The tracks its producers read beside the input.
    fn beside(&self) -> Vec<TrackRef> {
        self.parts.iter().filter_map(|part| part.producer.second()).collect()
    }
}

/// One result of a job.
pub(super) struct Part<P> {
    pub(super) producer: P,
    /// Its own flag to stop, once its result is dropped or replaced: the job goes on with the others.
    pub(super) stop: Stop,
    /// Where it shows, for a result over its input's run whole; `None` for one over a span alone (TL-255).
    pub(super) whole: Option<Option<ClockSpan>>,
    /// Where the ticks its producer reads end; `None` for one that reads all the input gets.
    pub(super) until: Option<Tick>,
    /// What of its run is counted among what scripts and agents add; `None` for a person's.
    pub(super) added: Option<Added>,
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
    let held = captures.clone();
    let results: Vec<RunId> = job.parts.iter().map(|part| part.producer.run()).collect();
    let work = Box::pin(async move {
        run(kind, &*task, &captures, job).await;
        H::job_ended(&task, actor);
    });
    if let Err(error) = session.spawn(kind.task, work) {
        failed(kind, &error);
        for result in results {
            if !settle(kind, (&**session, &held), (result, None), false) {
                let_go(&**session, &held, result);
            }
        }
        session.work().jobs().end(id, Ended::Failed("no task started"));
    }
    session.note(ChangeKind::Jobs);
}

/// Runs `job` to its end, closes its producers and says how it ended.
async fn run<H: Host, S, P: Producer>(kind: &Kind<S>, session: &H, captures: &Captures, mut job: Job<P>) {
    let ended = steps(kind, session, captures, &mut job).await;
    let ended = match ended {
        Ok(true) => show_whole(kind, captures, &mut job).map(|()| true),
        ended => ended,
    };
    let ended = ended.and_then(|done| {
        if done {
            on_track(captures, job.input).map(|()| true)
        } else {
            Ok(false)
        }
    });
    for part in job.parts {
        end(kind, (session, captures), part, ended == Ok(true));
    }
    let how = match &ended {
        Ok(true) => Ended::Done,
        Ok(false) => Ended::Cancelled,
        Err(error) => Ended::Failed(error),
    };
    session.work().jobs().end(job.id, how);
    session.note(ChangeKind::Jobs);
}

/// Whether what a job read is still on its track, or still written: a result over a run that is not goes with it.
///
/// # Errors
///
/// That it is not, so the job leaves nothing.
fn on_track(captures: &Captures, input: TrackRef) -> Result<(), String> {
    if runs_over(captures.store(), input.track).contains(&input.run) {
        Ok(())
    } else {
        Err("the run it read is no longer on the timeline, so no result is kept".to_owned())
    }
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

/// Steps `job`'s producers until all the input holds sealed is read, and no more of it comes: `true`; `false` once the
/// job is asked to stop.
async fn steps<H: Host, S, P: Producer>(kind: &Kind<S>, session: &H, captures: &Captures, job: &mut Job<P>) -> Result<bool, String> {
    let beside = job.beside();
    let mut growth = Growth::of(captures.store(), job.input).with(beside.clone());
    let mut before = None;
    loop {
        end_stopped(kind, session, captures, job);
        if job.stop.asked() || job.parts.is_empty() {
            return Ok(false);
        }
        // read before the step: what a run that ended held is then sealed, and this step reads it all
        let grows = grows(session, captures, (job, &growth));
        let lags = beside.iter().any(|second| captures.store().is_written(second.run));
        let Some(stepped) = round(kind, (session, captures), job)? else {
            continue;
        };
        // what the input holds past the end of a second track still written is read once that gets there
        let grows = grows || (lags && !stepped.all);
        let phase = phase(kind, (stepped.all, grows));
        session.work().jobs().progress(job.id, stepped.done.unbounded(), phase);
        let stuck = before.replace(stepped.read) == Some(stepped.read);
        match after(grows, (stepped.all, stuck))? {
            After::Done => return Ok(true),
            After::Wait => growth.past(stepped.sealed, &job.stops()).await,
            // a short job does not wait for the end of this one (PLAT-88)
            After::More => sw_compute::next_turn().await,
        }
    }
}

/// What a job of `kind` says it does after a round that read `all` the input holds, over a run that `grows` still or not.
fn phase<S>(kind: &Kind<S>, (all, grows): (bool, bool)) -> &'static str {
    if all && grows { FOLLOWING } else { kind.phase }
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
        end(kind, (session, captures), part, false);
    }
}

/// Whether more of what `job` reads may come: its input's run is still written and recorded, and a part reads all of it
/// or a span the run does not hold sealed yet.
fn grows<H: Host, P>(session: &H, captures: &Captures, (job, growth): (&Job<P>, &Growth)) -> bool {
    let run = job.input.run;
    let recorded = !growth.ended() && captures.store().is_written(run) && session.tapes().grows(run);
    recorded && job.parts.iter().any(|part| part.until.is_none_or(|until| !sealed_to(captures, job.input, until)))
}

/// Whether `captures` hold `input` sealed up to `until`; a run that does not read is not, and the job's step says why.
fn sealed_to(captures: &Captures, input: TrackRef, until: Tick) -> bool {
    let end = captures
        .store()
        .read_run(input.run)
        .and_then(|held| held.chain_of(input.track).sealed_end(input.track));
    end.is_ok_and(|end| end.last_tick.is_some_and(|last| last >= until.0))
}

/// One step of each of `job`'s producers: how far the one behind the others got; `None` when one was asked to stop as it
/// stepped, its store closed under it.
fn round<H: Host, S, P: Producer>(
    kind: &Kind<S>,
    (session, captures): (&H, &Captures),
    job: &mut Job<P>,
) -> Result<Option<Stepped>, String> {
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
        if let Some(added) = &mut part.added {
            added.grown((session, captures), part.producer.run())?;
        }
        let written = part.producer.written();
        if written > 0 {
            show(kind, part)?;
        }
        set_written(kind, (session, captures), (part.producer.run(), written));
        least = Some(least.map_or(stepped, |least| least.behind(stepped)));
    }
    Ok(least)
}

/// Shows the result of `part`, before what it takes the place of goes.
///
/// # Errors
///
/// Why the store refuses it.
fn show<S, P: Producer>(kind: &Kind<S>, part: &mut Part<P>) -> Result<(), String> {
    part.producer.show().map_err(|error| {
        failed(kind, &error);
        error.to_string()
    })
}

/// Shows the results of `job`, done, empty ones too, over what its input's run covers now that it ended, where they
/// show elsewhere: a result begun while the run was recorded shows with no end.
///
/// # Errors
///
/// Why the store shows one of them nowhere.
fn show_whole<S, P: Producer>(kind: &Kind<S>, captures: &Captures, job: &mut Job<P>) -> Result<(), String> {
    for part in &mut job.parts {
        show(kind, part)?;
    }
    let covered = span::covered(captures, job.input);
    if covered.is_empty() {
        return Ok(());
    }
    for part in &mut job.parts {
        let elsewhere = part.whole.is_some_and(|shown| shown.as_slice() != covered.as_slice());
        if elsewhere && let Err(error) = part.producer.show_over(&covered) {
            failed(kind, &error);
        }
    }
    Ok(())
}

/// Closes the run of `part`, which its job is through with, `done` or not, and drops it when its result is no longer
/// listed.
fn end<H: Host, S, P: Producer>(kind: &Kind<S>, (session, captures): (&H, &Captures), part: Part<P>, done: bool) {
    let result = part.producer.run();
    let written = close(kind, captures, part.producer, false);
    // what the close still wrote; at the limit no other result begins
    if let Some(mut added) = part.added {
        added.grown((session, captures), result).ok();
    }
    if !settle(kind, (session, captures), (result, written), done) {
        let_go(session, captures, result);
    }
}

/// Closes the run of `producer`, what is still open written, and hides it when `dropped`: what it holds.
pub(super) fn close<S, P: Producer>(kind: &Kind<S>, captures: &Captures, producer: P, dropped: bool) -> Option<u64> {
    let result = producer.run();
    let closed = producer.finish();
    if dropped {
        discard(captures, result);
    }
    match closed {
        Ok(written) => Some(written),
        Err(error) => {
            failed(kind, &error);
            None
        }
    }
}
