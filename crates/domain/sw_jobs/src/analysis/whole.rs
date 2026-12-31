//! Results made whole: each computation writes a finished run of its own, and that run takes the place of the one before.
//!
//! The other kinds write one run piece by piece while the input grows. A script makes its whole result at once, so its
//! part of a lane keeps one [Entry] through every computation: what it shows changes only when the next run is written
//! ([swap]). A computation that fails or is cancelled so leaves what was there.
//!
//! While its job runs, [Entry::output] is a finished run, not one that is written. A job finds its entry by its id: a
//! later job of the same part takes the entry over ([take_over]), and the earlier one then finds none.

use super::growth::Growth;
use super::replace::let_go;
use super::{Entry, Kind, Results, retire, room, span, store_now};
use crate::jobs::Stop;
use crate::work::{Host, Reply, locked};
use eventfull_core::ClockSpan;
use sw_analyses_api::ResultLane;
use sw_api_types::{RunId, TimeRange, TrackRef};
use sw_capture::eventfull_store::{MEMORY_BYTES_MIN, RunOptions, Storage};
use sw_capture::{Captures, Tick};
use sw_session_api::{ChangeKind, JobId};
use wire_weaver::call::BoxFuture;

/// A part of a lane: the track it is of and the lane.
pub(crate) type At = (TrackRef, ResultLane);

/// A part of a lane that has no entry yet.
pub(crate) struct New<S> {
    pub(crate) at: At,
    pub(crate) span: Option<TimeRange>,
    pub(crate) settings: S,
    /// What it shows until it is computed.
    pub(crate) output: TrackRef,
}

/// How a job ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Came {
    /// It did all its work.
    Done,
    /// It was asked to stop.
    Stopped,
    /// It failed.
    Failed,
}

/// Lets the entry of `at` be written by `job` from now on, over `span`, its settings changed by `change`; with a flag to
/// stop where the job runs. The job that wrote it before is asked to stop. What the entry shows; `None` where there
/// is no such entry.
pub(crate) fn take_over<H: Host, S>(
    kind: &Kind<S>,
    session: &H,
    (at, span): (At, Option<TimeRange>),
    (job, stop): (JobId, Option<Stop>),
    change: impl FnOnce(&mut S),
) -> Option<TrackRef> {
    let (store, captures) = store_now(session);
    let mut list = locked((kind.results)(session.work()));
    let mut entries = list.of(kind, (store, &captures)).iter_mut();
    let entry = entries.find(|entry| (entry.input, entry.lane) == at)?;
    let before = core::mem::replace(&mut entry.running, stop);
    if let Some(before) = before {
        before.ask();
    }
    entry.job = Some(job);
    entry.span = span;
    entry.refused = false;
    change(&mut entry.settings);
    Some(entry.output)
}

/// Lists `new`, written by `job`.
///
/// # Errors
///
/// The limit of results.
pub(crate) fn add<H: Host, S>(kind: &Kind<S>, session: &H, new: New<S>, (job, stop): (JobId, Option<Stop>)) -> Reply<()> {
    let (store, captures) = store_now(session);
    let mut list = locked((kind.results)(session.work()));
    let (input, lane) = new.at;
    room(kind, &mut list, (store, &captures), (input, &[lane]))?;
    list.of(kind, (store, &captures)).push(Entry {
        input,
        read: input.run,
        lane,
        settings: new.settings,
        span: new.span,
        job: Some(job),
        output: new.output,
        written: 0,
        running: stop,
        kept: false,
        before: Vec::new(),
        refused: false,
    });
    Ok(())
}

/// Lets the entry `job` writes show `new`, a finished run already on the timeline that holds `written`, in place of
/// what it showed. `false` where the job has no entry any more: the caller drops the new run.
pub(crate) fn swap<H: Host, S>(
    kind: &Kind<S>,
    (session, captures): (&H, &Captures),
    job: JobId,
    (new, written): (TrackRef, u64),
    change: impl FnOnce(&mut S),
) -> bool {
    let (old, before, read) = {
        let mut list = locked((kind.results)(session.work()));
        let Some(entry) = running(&mut list, job) else { return false };
        let old = core::mem::replace(&mut entry.output, new);
        let read = core::mem::replace(&mut entry.read, entry.input.run);
        entry.written = written;
        change(&mut entry.settings);
        (old, core::mem::take(&mut entry.before), (read != entry.input.run).then_some(read))
    };
    // before the old one goes: a reader whose input is gone would go with it
    session.work().over((old.run, new.run));
    for before in &before {
        retire(session, captures, before);
    }
    for run in core::iter::once(old.run).chain(read) {
        go(session, captures, run);
    }
    session.note(ChangeKind::Jobs);
    true
}

/// Notes that `job`, whose entry shows `output`, ended as `came`. An entry with nothing computed, as `empty` says, gives
/// its place back to what it was to replace; where there is none, one that was stopped goes, and one that failed stays
/// and its job says why. One that was stopped stays too where its lane has another part: without it the lane would lack
/// it, and it would begin again by itself. `tell` changes the settings of those that come back.
pub(crate) fn end<H: Host, S>(
    kind: &Kind<S>,
    (session, captures): (&H, &Captures),
    (job, output, came): (JobId, RunId, Came),
    (empty, tell): (impl Fn(&S) -> bool, impl Fn(&mut S)),
) {
    let mut list = locked((kind.results)(session.work()));
    let Some(at) = list.entries.iter().position(|entry| entry.job == Some(job) && entry.running.is_some()) else {
        let is_shown = ended_unlisted(&mut list.entries, (job, output));
        drop(list);
        if !is_shown {
            go(session, captures, output);
        }
        return;
    };
    if leaves(&list.entries, at, (came, empty)) {
        let back = give_back(&mut list.entries, at, (job, tell));
        drop(list);
        if let Some(back) = back {
            session.work().over((output, back));
        }
        go(session, captures, output);
        return;
    }
    let Some(entry) = list.entries.get_mut(at) else { return };
    entry.running = None;
    // only the person computes it again: the run its input was written to anew gave nothing
    entry.refused = came != Came::Done && entry.waits();
    let before = core::mem::take(&mut entry.before);
    drop(list);
    for old in &before {
        retire(session, captures, old);
    }
}

/// Notes that `job` ended, which writes none of `entries` itself: whether `output`, its run, still belongs to one. It
/// does where the entry waits to be replaced, and where a later job took the entry over with what it shows.
fn ended_unlisted<S>(entries: &mut [Entry<S>], (job, output): (JobId, RunId)) -> bool {
    let mut held = entries.iter_mut().flat_map(|entry| &mut entry.before);
    if let Some(held) = held.find(|held| held.job == Some(job)) {
        held.running = None;
        return true;
    }
    entries.iter().any(|entry| entry.output.run == output)
}

/// Whether the entry at place `at` of `entries` goes, whose job ended as `came`: nothing is computed on it, as `empty`
/// says, and it has a place to give back, or it was stopped and its lane has no other part.
fn leaves<S>(entries: &[Entry<S>], at: usize, (came, empty): (Came, impl Fn(&S) -> bool)) -> bool {
    let Some(entry) = entries.get(at).filter(|entry| came != Came::Done && empty(&entry.settings)) else {
        return false;
    };
    !entry.before.is_empty() || (came == Came::Stopped && is_alone(entries, at))
}

/// Takes the entry at place `at` out of `entries` and puts back what it was to replace, as results of `job` whose
/// settings `tell` changes: the run of the last one, `None` where there is none.
fn give_back<S>(entries: &mut Vec<Entry<S>>, at: usize, (job, tell): (JobId, impl Fn(&mut S))) -> Option<RunId> {
    let before = entries.remove(at).before;
    let back = before.last().map(|old| old.output.run);
    entries.extend(before.into_iter().map(|mut old| {
        tell(&mut old.settings);
        Entry { job: Some(job), refused: true, ..old }
    }));
    back
}

/// Whether the entry at place `at` of `entries` is the only part of its lane.
fn is_alone<S>(entries: &[Entry<S>], at: usize) -> bool {
    let lane = |entry: &Entry<S>| (entry.input.track, entry.lane);
    let own = entries.get(at).map(lane);
    entries.iter().filter(|entry| Some(lane(entry)) == own).count() == 1
}

/// The entry of `list` that `job` writes while it runs.
fn running<S>(list: &mut Results<S>, job: JobId) -> Option<&mut Entry<S>> {
    list.entries.iter_mut().find(|entry| entry.job == Some(job) && entry.running.is_some())
}

/// Takes `run` off the timeline and drops it once nothing reads it; one already dropped stays so.
pub(crate) fn go<H: Host>(session: &H, captures: &Captures, run: RunId) {
    if captures.store().run_record(run).is_ok() {
        let_go(session, captures, run);
    }
}

/// Drops `run` of `captures`, written and never listed.
pub(crate) fn drop_run<H: Host>(session: &H, captures: &Captures, run: RunId) {
    super::drop_run(session, captures, run);
}

/// Whether a job writes the entry of `at` now.
pub(crate) fn is_running<H: Host, S>(kind: &Kind<S>, session: &H, at: At) -> bool {
    let list = locked((kind.results)(session.work()));
    list.entries.iter().any(|entry| (entry.input, entry.lane) == at && entry.running.is_some())
}

/// Asks the job that writes the entry of `at` to stop, where one does.
pub(crate) fn ask_to_stop<H: Host, S>(kind: &Kind<S>, session: &H, at: At) {
    let list = locked((kind.results)(session.work()));
    let entry = list.entries.iter().find(|entry| (entry.input, entry.lane) == at);
    if let Some(stop) = entry.and_then(|entry| entry.running.as_ref()) {
        stop.ask();
    }
}

/// What `what` says of the settings of the entry `job` writes; `None` where it writes none.
pub(crate) fn of_job<H: Host, S, T>(kind: &Kind<S>, session: &H, job: JobId, what: impl FnOnce(&S) -> T) -> Option<T> {
    let mut list = locked((kind.results)(session.work()));
    running(&mut list, job).map(|entry| what(&entry.settings))
}

/// A part of a lane to compute again: where it is, the span it covers alone, its settings and the job it had last.
pub(crate) type Due<S> = (At, Option<TimeRange>, S, Option<JobId>);

/// The parts of `kind` whose settings `due` names, of the session's store now, those a job writes included. One whose
/// input was computed again is left out: [super::lane::lacking] names it once that input is there.
pub(crate) fn due<H: Host, S: Clone>(kind: &Kind<S>, session: &H, due: impl Fn(&S) -> bool) -> Vec<Due<S>> {
    let (store, captures) = store_now(session);
    let mut list = locked((kind.results)(session.work()));
    let entries = list.of(kind, (store, &captures)).iter();
    let named = entries.filter(|entry| !entry.waits() && due(&entry.settings));
    named
        .map(|entry| ((entry.input, entry.lane), entry.span, entry.settings.clone(), entry.job))
        .collect()
}

/// Changes the settings of the entry of `at` by `change`.
pub(crate) fn change<H: Host, S>(kind: &Kind<S>, session: &H, at: At, change: impl FnOnce(&mut S)) {
    let mut list = locked((kind.results)(session.work()));
    let entry = list.entries.iter_mut().find(|entry| (entry.input, entry.lane) == at);
    if let Some(entry) = entry {
        change(&mut entry.settings);
    }
}

/// Forgets the results of `kind` when `session` left their store: the jobs that still compute one are asked to stop.
/// What each shows is a finished run, so the store keeps it.
pub(crate) fn leave<H: Host, S>(kind: &Kind<S>, session: &H) {
    let mut list = locked((kind.results)(session.work()));
    if list.store != Some(session.store()) {
        list.forget();
    }
    list.left.clear();
}

/// The options of a finished run over `input`: the `last` one of its job is written where the kind's setting says, one
/// that another soon follows in RAM alone.
pub(crate) fn options<H: Host, S>(kind: &Kind<S>, (session, captures): (&H, &Captures), (input, last): (TrackRef, bool)) -> RunOptions {
    let storage = if last {
        super::keep::storage(kind, session, captures, input)
    } else {
        super::bound_unsaved(captures, session.memory_max());
        Storage::Unsaved { bytes_max: session.memory_max().get().max(MEMORY_BYTES_MIN) }
    };
    let nonce = session.tapes().take_nonce();
    RunOptions { nonce, storage, ..captures.run_options(nonce) }
}

/// Where a result over all of `input`, which ended, shows: over what its run covers; empty for all of the timeline.
pub(crate) fn covered(captures: &Captures, input: TrackRef) -> Vec<ClockSpan> {
    span::covered(captures, input)
}

/// An input while it is recorded: whether more of it comes, and the wait for it.
pub(crate) struct Live {
    input: TrackRef,
    /// Where the ticks that are read end; `None` for all the input gets.
    until: Option<Tick>,
    growth: Growth,
}

impl Live {
    /// `input` of `captures` from now on, read up to `until`.
    pub(crate) fn of(captures: &Captures, input: TrackRef, until: Option<Tick>) -> Self {
        Self { input, until, growth: Growth::of(captures.store(), input) }
    }

    /// Whether more of what is read may come. Ask it before the input is read: what a run that ended holds is then all
    /// there.
    pub(crate) fn grows<H: Host>(&self, session: &H, captures: &Captures) -> bool {
        let TrackRef { run, track } = self.input;
        let store = captures.store();
        let sealed_to = |until: Tick| {
            let end = store.read_run(run).and_then(|held| held.chain_of(track).sealed_end(track));
            end.is_ok_and(|end| end.last_tick.is_some_and(|last| last >= until.0))
        };
        let recorded = !self.growth.ended() && store.is_written(run) && session.tapes().grows(run);
        recorded && !self.until.is_some_and(sealed_to)
    }

    /// Waits until the input may hold more and `pause` is over, or `stop` is asked. A run that ended ends the pause.
    pub(crate) async fn more(&mut self, captures: &Captures, stop: &Stop, mut pause: BoxFuture<'static, ()>) {
        self.growth.past(0, core::slice::from_ref(stop)).await;
        let store = captures.store();
        core::future::poll_fn(|cx| {
            // polled first, so that it wakes the task; to look again is no reason to end the pause
            let _look = stop.poll_asked(cx);
            if self.growth.poll_ended(store, cx) || stop.asked() {
                return core::task::Poll::Ready(());
            }
            pause.as_mut().poll(cx)
        })
        .await;
        self.growth.rest();
    }
}
