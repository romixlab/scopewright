//! An analysis follows its lane (TL-244): a result per run on the input's track, each a part of one result lane.
//!
//! A file placed onto a track later is a run of its own over the same track id, and its part reads that run alone and
//! shows over its span, so the gap between two files stays a gap. A track takes a kind several times (TL-249): the
//! parts of one result lane are the entries whose input is a track of that id and whose lane is its number; their
//! settings are the lane's. A start on a lane begins the part of each run it lacks, or every part anew with other
//! settings; a start on no lane begins a new one. [fill] begins the part of a run placed later, as the kind's setting
//! says, and drops the part of a run no longer on the lane. A lane over a span of session time (TL-255) has parts over
//! the runs that span covers alone, and keeps its span through every start on it.

use super::replace::{Listed, left};
use super::{Entry, Kind, On, drop_where, runs_over, span, store_now};
use crate::work::{Host, Reply, locked};
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_session_api::{JobId, ResultLane, SessionError};
use sw_settings::AddedRun;
use wire_weaver::call::CallError;

/// The runs on the lane of `track` in `store` that `kind` reads: those shown over it, then those written now.
pub(crate) fn runs<S>(kind: &Kind<S>, store: &Store, track: TrackId) -> Vec<RunId> {
    let runs = crate::analysis::runs_over(store, track).into_iter();
    runs.filter(|run| (kind.reads)(store, TrackRef { run: *run, track })).collect()
}

/// The runs on the lane of `track` that `kind` reads and that have no part among `parts`; a run still written waits
/// until it closes, unless `kind` begins it live.
pub(crate) fn waiting<S>(kind: &Kind<S>, store: &Store, track: TrackId, parts: &[RunId]) -> Vec<RunId> {
    let runs = runs(kind, store, track).into_iter();
    runs.filter(|run| !parts.contains(run) && (kind.live || !store.is_written(*run))).collect()
}

/// Begins the part of a lane of a kind over one run of its input track, as a job of the actor.
pub(crate) type Part<H, S> = fn((&Arc<H>, ActorId), TrackRef, On<S>) -> Reply<JobId>;

/// A result lane of `kind`: its input track, its number, the span it covers alone, the runs its parts read and the
/// settings of its newest part.
struct Lane<S> {
    track: TrackId,
    lane: ResultLane,
    span: Option<TimeRange>,
    parts: Vec<RunId>,
    /// The runs written in place of what a part read, that part still shown (TL-330).
    anew: Vec<RunId>,
    settings: S,
}

/// The lanes `entries` make up, in the order of their first part.
fn lanes<S: Clone>(entries: &[Entry<S>]) -> Vec<Lane<S>> {
    let mut lanes: Vec<Lane<S>> = Vec::new();
    for entry in entries {
        // one refused is not begun by itself again, nor one whose job gives its place back: it counts as there
        let (part, anew) = if entry.waits() && !entry.refused && !entry.gives_back() {
            (None, Some(entry.input.run))
        } else {
            (Some(entry.input.run), None)
        };
        match lanes.iter_mut().find(|lane| (lane.track, lane.lane) == (entry.input.track, entry.lane)) {
            Some(lane) => {
                lane.parts.extend(part);
                lane.anew.extend(anew);
                lane.settings = entry.settings.clone();
            }
            None => lanes.push(Lane {
                track: entry.input.track,
                lane: entry.lane,
                span: entry.span,
                parts: part.into_iter().collect(),
                anew: anew.into_iter().collect(),
                settings: entry.settings.clone(),
            }),
        }
    }
    lanes
}

/// Lane `lane` of `kind` over `track` in `session`, if it has a part; with `None`, the number a new lane over `track`
/// takes: the one after the highest it has, else the first.
fn lane_of<H: Host, S: Clone>(kind: &Kind<S>, session: &H, (track, lane): (TrackId, Option<ResultLane>)) -> (ResultLane, Option<Lane<S>>) {
    let (store, captures) = store_now(session);
    let mut list = locked((kind.results)(session.work()));
    let mut lanes = lanes(list.of(kind, (store, &captures))).into_iter().filter(|on| on.track == track);
    match lane {
        Some(lane) => (lane, lanes.find(|on| on.lane == lane)),
        None => (lanes.map(|on| ResultLane(on.lane.0.saturating_add(1))).max().unwrap_or(ResultLane(0)), None),
    }
}

/// Runs `kind` with `settings` over lane `lane` of `input`'s track, a part per run it reads, each begun by `part`; with
/// no lane, over a new one beside those the track has (TL-249). A new lane covers `span` alone (TL-255); a lane there
/// keeps its own. With the lane's own settings only the parts it lacks are begun, if it lacks any; else every part
/// anew, and a part of a run gone from the lane is dropped. A run still written waits, unless `kind` begins it live, it
/// is `input`'s or it has its part. `input`'s part begins first, and its refusal begins none. Answers the job of
/// `input`'s part, else the first begun.
///
/// # Errors
///
/// [span::uncovered] for a span that covers no run of the track; what `part` answers for `input`, or for the first
/// other run when none began; a refusal of another run's part is logged.
pub(crate) fn start<H: Host, S: Clone + PartialEq>(
    kind: &Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    (input, (lane, span), settings): (TrackRef, (Option<ResultLane>, Option<TimeRange>), S),
    part: Part<H, S>,
) -> Reply<JobId> {
    let part = |input, settings| part((session, actor), input, settings);
    let session = &**session;
    let (number, lane) = lane_of(kind, session, (input.track, lane));
    let span = lane.as_ref().map_or(span, |lane| lane.span);
    let parts = lane.as_ref().map_or(&[][..], |lane| &lane.parts);
    let on = runs_of(kind, session, (input, parts), span).ok_or_else(span::uncovered)?;
    let lane = lane.filter(|lane| lane.settings == settings);
    let lacking: Vec<RunId> = lane.map_or_else(Vec::new, |lane| {
        let lacking = on.iter().filter(|run| !lane.parts.contains(run));
        lacking.copied().collect()
    });
    let anew = lacking.is_empty();
    let mut others = if anew { on.clone() } else { lacking };
    let asked = others.iter().position(|run| *run == input.run).map(|at| others.remove(at));
    let asked = asked.map(|_| part(input, (number, span, settings.clone()))).transpose()?;
    if anew {
        let gone = |entry: &Entry<S>| entry.input.track == input.track && entry.lane == number && !on.contains(&entry.input.run);
        drop_where(kind, session, gone);
    }
    let mut begun = asked;
    let mut refused = Vec::new();
    for run in others {
        match part(TrackRef { run, track: input.track }, (number, span, settings.clone())) {
            Ok(job) => _ = begun.get_or_insert(job),
            Err(error) => refused.push(error),
        }
    }
    let mut refused = refused.into_iter();
    let answer = begun.ok_or_else(|| refused.next().unwrap_or(CallError::Api(SessionError::NotFound)));
    refused.for_each(|error| not_begun(kind, &error));
    answer
}

/// The runs a lane over `span` of `input`'s track has parts over: those of [runs] it covers, but those still written
/// where `kind` begins none live, other than `input`'s and those of `parts`, which follow theirs (TL-300); `input`'s
/// first where it covers it. `None` where it covers none.
pub(crate) fn runs_of<H: Host, S>(
    kind: &Kind<S>,
    session: &H,
    (input, parts): (TrackRef, &[RunId]),
    span: Option<TimeRange>,
) -> Option<Vec<RunId>> {
    let (_, captures) = store_now(session);
    let store = captures.store();
    let covers = |run: RunId| span::covers(session, &captures, TrackRef { run, track: input.track }, span);
    let mut on = runs(kind, store, input.track);
    let leaving = session.work().listed().leaving;
    on.retain(|run| {
        !leaving.contains(run) && (kind.live || *run == input.run || parts.contains(run) || !store.is_written(*run)) && covers(*run)
    });
    if !on.contains(&input.run) && covers(input.run) {
        on.insert(0, input.run);
    }
    (!on.is_empty()).then_some(on)
}

/// Brings each lane of `kind` in `session` up to the runs on it: drops the part of a run no longer there, and begins
/// with `part` the part of a run placed on it later when the kind's setting computes it at once.
pub(crate) fn fill<H: Host, S: Clone>(kind: &Kind<S>, (session, actor): (&Arc<H>, ActorId), part: Part<H, S>) {
    for (input, on) in lacking(kind, &**session) {
        let lane = on.0;
        if let Err(error) = part((session, actor), input, on) {
            refused(kind, (session, actor), (input, &[lane]), &error);
        }
    }
}

/// The parts [fill] begins: each run a lane of `kind` in `session` lacks, with the lane; none where the kind's setting
/// lets them wait. Drops the part of a run no longer on its lane, but one whose input was computed again (TL-330).
pub(crate) fn lacking<H: Host, S: Clone>(kind: &Kind<S>, session: &H) -> Vec<(TrackRef, On<S>)> {
    let (store, captures) = store_now(session);
    if captures.store().snapshot().is_err() {
        return Vec::new();
    }
    let (lanes, parts) = {
        let mut list = locked((kind.results)(session.work()));
        let entries = list.of(kind, (store, &captures));
        let parts: Vec<Reads> = entries.iter().map(|entry| (entry.output.run, entry.input, entry.read)).collect();
        (lanes(entries), parts)
    };
    let listed = session.work().listed();
    let gone: Vec<Reads> = parts.into_iter().filter(|part| gone(kind, captures.store(), part, &listed)).collect();
    drop_where(kind, session, |entry| {
        entry.running.is_none() && gone.contains(&(entry.output.run, entry.input, entry.read))
    });
    if (kind.added)(&session.analysis()) == AddedRun::Wait {
        return Vec::new();
    }
    let mut lacking = Vec::new();
    for lane in lanes {
        let mut runs = waiting(kind, captures.store(), lane.track, &lane.parts);
        runs.retain(|run| !listed.leaving.contains(run));
        // one that ended with nothing to read is asked too: the refusal says so on the lane
        let ended = |run: &RunId| listed.results.contains(run) && !captures.store().is_written(*run);
        let anew: Vec<RunId> = lane.anew.iter().copied().filter(|run| ended(run) && !runs.contains(run)).collect();
        let inputs = runs.into_iter().chain(anew).map(|run| TrackRef { run, track: lane.track });
        let covered = inputs.filter(|input| span::covers(session, &captures, *input, lane.span));
        lacking.extend(covered.map(|input| (input, (lane.lane, lane.span, lane.settings.clone()))));
    }
    lacking
}

/// A part: the run it is written to, its input and the run it read.
type Reads = (RunId, TrackRef, RunId);

/// Whether what a part of a lane of `kind` reads is no longer on its track in `store`. One whose input was computed
/// again stays while the run written in its place, or the one before, is there or still to come.
fn gone<S>(kind: &Kind<S>, store: &Store, (_, input, read): &Reads, listed: &Listed) -> bool {
    if input.run == *read {
        return !runs(kind, store, input.track).contains(read);
    }
    let on = runs_over(store, input.track);
    let there = on.contains(&input.run) || on.contains(read) || store.is_written(input.run);
    !there && !listed.results.contains(&input.run) && !listed.leaving.contains(&input.run)
}

/// The parts of `lanes` of `kind` over `input` did not begin because of `error`: it is logged, and said on each lane
/// that shows a result from before (TL-330).
pub(crate) fn refused<H: Host, S>(
    kind: &Kind<S>,
    session: (&Arc<H>, ActorId),
    (input, lanes): (TrackRef, &[ResultLane]),
    error: &CallError<SessionError>,
) {
    not_begun(kind, error);
    left(kind, session, |entry| entry.input == input && lanes.contains(&entry.lane), error);
}

/// A part of a lane of `kind` did not begin because of `error`.
pub(crate) fn not_begun<S>(kind: &Kind<S>, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "analysis.part_not_begun",
        "a part of a lane of {job} did not begin: {error}",
        job: str = kind.path,
        error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
    );
}
