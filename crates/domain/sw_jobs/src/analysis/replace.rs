//! A result computed again takes the place of the one before only once it shows (TL-330).
//!
//! The one before stays on the timeline, held by the new one ([Entry::before]), until the new one wrote something or
//! its job is done. A new one that fails or is cancelled with nothing written goes instead, and the one before is the
//! lane's result again, with the job that says why. One with other settings than before is replaced at once.
//!
//! What reads a replaced result is not dropped with it: its entry names the new run as its input from then on
//! ([AnyResults::over]), and shows what it read before until its own new part shows. Its new part begins by itself where the
//! kind's setting computes it, else with Compute again. The run it read is kept for it, off the timeline ([let_go]):
//! a result is stale only while the store knows what it read.

use super::{Entry, Kind, Results, drop_run, retire, runs_over};
use crate::jobs::Ended;
use crate::work::{Host, locked};
use std::sync::Arc;
use sw_api_types::{ActorId, LimitError, RunId};
use sw_capture::Captures;
use sw_session_api::{ChangeKind, JobId, SessionError};
use sw_settings::AddedRun;
use wire_weaver::call::CallError;

impl<S> Entry<S> {
    /// Whether it holds a result of the run that is its input again, what it reads given up: its job ends with nothing,
    /// and gives its place back to that one.
    pub(super) fn gives_back(&self) -> bool {
        self.running.is_some() && self.written == 0 && self.before.iter().any(|old| old.read == self.input.run)
    }
}

impl<S: PartialEq> Entry<S> {
    /// Holds those of `old`, the results of its lane it takes the place of, that show with the same settings, over
    /// whichever span: the rest, which go now. A job that still writes one it holds is asked to stop there.
    pub(super) fn hold(&mut self, old: Vec<Self>) -> Vec<Self> {
        let mut going = Vec::new();
        for mut old in old {
            let held = core::mem::take(&mut old.before);
            let shows = old.written > 0 || held.is_empty();
            let same = old.settings == self.settings;
            let (keep, rest) = if same { (&mut self.before, held) } else { (&mut going, held) };
            keep.extend(rest);
            if same && shows {
                if let Some(stop) = &old.running {
                    stop.ask();
                }
                self.before.push(old);
            } else {
                going.push(old);
            }
        }
        going
    }
}

/// Lets the results of `kind` that `gone` names, parts of a lane over runs it covers no more, go once the result `job`
/// writes shows: that one holds them till then ([Entry::hold]). They go at once where it shows already.
pub(super) fn give_way<H: Host, S: PartialEq>(kind: &Kind<S>, session: &H, job: JobId, gone: impl Fn(&Entry<S>) -> bool) {
    let (store, captures) = super::store_now(session);
    let mut list = locked((kind.results)(session.work()));
    let entries = list.of(kind, (store, &captures));
    let mut going: Vec<Entry<S>> = entries.extract_if(.., |entry| gone(entry)).collect();
    if going.is_empty() {
        return;
    }
    let new = entries.iter_mut().find(|entry| entry.job == Some(job));
    if let Some(new) = new.filter(|new| new.running.is_some() && new.written == 0) {
        going = new.hold(going);
    }
    drop(list);
    for old in &going {
        retire(session, &captures, old);
    }
    session.note(ChangeKind::Jobs);
}

/// The runs of the results of every analysis.
#[derive(Default)]
pub(crate) struct Listed {
    /// Those the results are written to.
    pub(crate) results: Vec<RunId>,
    /// Those that show until the one computed in their place does.
    pub(crate) leaving: Vec<RunId>,
    /// Those a result was computed over that still shows, another run written in their place.
    pub(crate) read: Vec<RunId>,
}

/// The results of one analysis, whatever its settings.
pub(crate) trait AnyResults {
    /// Adds the runs of the results to `listed`.
    fn list(&self, listed: &mut Listed);

    /// Lets the results whose input is run `old` have run `new` as it, written in its place: they are parts over `new`
    /// to begin, and show what they read before until those do.
    fn over(&mut self, runs: (RunId, RunId));
}

impl<S> AnyResults for Results<S> {
    fn list(&self, listed: &mut Listed) {
        for entry in &self.entries {
            listed.results.push(entry.output.run);
            listed.leaving.extend(entry.before.iter().map(|old| old.output.run));
            let all = entry.before.iter().chain([entry]);
            listed.read.extend(all.filter(|entry| entry.waits()).map(|entry| entry.read));
        }
    }

    fn over(&mut self, (old, new): (RunId, RunId)) {
        for entry in &mut self.entries {
            for input in core::iter::once(&mut entry.input).chain(entry.before.iter_mut().map(|old| &mut old.input)) {
                if input.run == old {
                    input.run = new;
                }
            }
            entry.refused &= entry.input.run != new;
        }
    }
}

/// Drops run `run`, of a result that shows no more; one a result that still shows was computed over is only taken off
/// the timeline, and goes with that one.
pub(super) fn let_go<H: Host>(session: &H, captures: &Captures, run: RunId) {
    if !session.work().listed().read.contains(&run) {
        drop_run(session, captures, run);
    } else if let Err(error) = captures.unshow(run) {
        logweaver_marks::warn!(
            name: "analysis.not_unshown",
            "a replaced result still shows: {error}",
            error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
        );
    }
}

/// Lets the result of `kind` written to `result`, found in an opened project, have run `input` as its input, as its
/// recipe says: the run written in place of the one it read.
pub(crate) fn found_over<H: Host, S>(kind: &Kind<S>, session: &H, (result, input): (RunId, RunId)) {
    let (store, captures) = super::store_now(session);
    let mut list = locked((kind.results)(session.work()));
    let mut entries = list.of(kind, (store, &captures)).iter_mut();
    if let Some(entry) = entries.find(|entry| entry.output.run == result) {
        entry.input.run = input;
    }
}

/// Notes that run `result` holds `written` so far; what it is in place of goes with the first it holds.
pub(super) fn set_written<H: Host, S>(kind: &Kind<S>, (session, captures): (&H, &Captures), (result, written): (RunId, u64)) {
    let mut list = locked((kind.results)(session.work()));
    let entry = list.entries.iter_mut().find(|entry| entry.output.run == result);
    let Some(entry) = entry.filter(|entry| entry.written != written) else {
        return;
    };
    entry.written = written;
    let before = core::mem::take(&mut entry.before);
    drop(list);
    for old in &before {
        retire(session, captures, old);
    }
    session.note(ChangeKind::Jobs);
}

/// Notes that no job writes run `result` any more, closed with `written` written, its job `done` or not: whether it is
/// still the list's, its run then the list's to drop; else the job drops it. One that came to nothing gives its place
/// back to what it was to replace.
pub(super) fn settle<H: Host, S>(
    kind: &Kind<S>,
    (session, captures): (&H, &Captures),
    (result, written): (RunId, Option<u64>),
    done: bool,
) -> bool {
    let back = {
        let mut list = locked((kind.results)(session.work()));
        let Some(entry) = list.entries.iter_mut().find(|entry| entry.output.run == result) else {
            return stopped_before(&mut list, result);
        };
        entry.running = None;
        entry.written = written.unwrap_or(entry.written);
        // one that read a result dropped or given up meanwhile found nothing there
        let done = done && !entry.waits() && runs_over(captures.store(), entry.input.track).contains(&entry.input.run);
        if done || entry.written > 0 || entry.before.is_empty() {
            let before = core::mem::take(&mut entry.before);
            drop(list);
            for old in &before {
                retire(session, captures, old);
            }
            return true;
        }
        entry.before.last().map(|old| old.output.run)
    };
    // what reads it reads the one before again, while that is still held
    if let Some(back) = back {
        session.work().over((result, back));
    }
    let mut list = locked((kind.results)(session.work()));
    let Some(at) = list.entries.iter().position(|entry| entry.output.run == result) else {
        return stopped_before(&mut list, result);
    };
    let Entry { job, before, .. } = list.entries.remove(at);
    list.entries.extend(before.into_iter().map(|old| Entry { job, refused: true, ..old }));
    false
}

/// Notes that the job of `result`, held until the one in its place shows, ended: whether it is held.
fn stopped_before<S>(list: &mut Results<S>, result: RunId) -> bool {
    let mut held = list.entries.iter_mut().flat_map(|entry| &mut entry.before);
    held.find(|old| old.output.run == result).map(|old| old.running = None).is_some()
}

/// What becomes of a result whose new one was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Left {
    /// Its new one begins by itself once its input is written, or a job's slot is free.
    Follows,
    /// It stays, and its job says why.
    Told,
    /// It stays, and no job could say why: all of the list run.
    Untold,
}

/// Leaves the results of `kind` that `ours` names as they are, as their new ones were refused with `error`: a job of
/// `actor` that failed with it says so on their lane, unless they are begun later by themselves. `None` where `kind`
/// has none of them.
pub(crate) fn left<H: Host, S>(
    kind: &Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    ours: impl Fn(&Entry<S>) -> bool,
    error: &CallError<SessionError>,
) -> Option<Left> {
    let first = |results: &Results<S>| {
        let mut entries = results.entries.iter();
        entries.find(|entry| ours(entry)).map(|entry| (entry.input, entry.waits()))
    };
    let (input, waits) = first(&locked((kind.results)(session.work())))?;
    let captures = session.tapes().captures().clone();
    let store = captures.store();
    let slot = matches!(error, CallError::Api(SessionError::Limit { limit: LimitError::TooMany { .. } }));
    let computes = (kind.added)(&session.analysis()) == AddedRun::Compute;
    if waits && computes && (slot || store.is_written(input.run)) {
        return Some(Left::Follows);
    }
    let why = if runs_over(store, input.track).contains(&input.run) {
        error.to_string()
    } else {
        "what it reads has no result yet".to_owned()
    };
    let started = session.work().jobs().start(kind.path, actor, kind.phase);
    let job = started.ok().map(|(job, _)| job);
    if let Some(job) = job {
        session.work().jobs().end(job, Ended::Failed(&why));
    }
    let mut list = locked((kind.results)(session.work()));
    for entry in list.entries.iter_mut().filter(|entry| ours(entry)) {
        entry.refused = true;
        entry.job = job.or(entry.job);
    }
    drop(list);
    session.note(ChangeKind::Jobs);
    Some(if job.is_some() { Left::Told } else { Left::Untold })
}
