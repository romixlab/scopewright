//! An analysis follows its lane (TL-244): a result per run on the input's track, each a part of one result lane.
//!
//! A file placed onto a track later is a run of its own over the same track id, and its part reads that run alone and
//! shows over its span, so the gap between two files stays a gap. A track takes a kind several times (TL-249): the
//! parts of one result lane are the entries whose input is a track of that id and whose lane is its number; their
//! settings are the lane's. A start on a lane begins the part of each run it lacks, or every part anew with other
//! settings; a start on no lane begins a new one. [fill] begins the part of a run placed later, as the kind's setting
//! says, and drops the part of a run no longer on the lane.

use super::{Entry, Kind, drop_where, store_now};
use crate::work::{Host, Reply, locked};
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TrackId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_session_api::{JobId, ResultLane, SessionError};
use sw_settings::AddedRun;
use wire_weaver::call::CallError;

/// The runs on the lane of `track` in `store` that `kind` reads: those shown over it, then those written now.
pub(crate) fn runs<S>(kind: &Kind<S>, store: &Store, track: TrackId) -> Vec<RunId> {
    let runs = crate::offers::runs_over(store, track).into_iter();
    runs.filter(|run| (kind.reads)(store, TrackRef { run: *run, track })).collect()
}

/// The runs on the lane of `track` that `kind` reads and that have no part among `parts`; a run still written waits
/// until it closes.
pub(crate) fn waiting<S>(kind: &Kind<S>, store: &Store, track: TrackId, parts: &[RunId]) -> Vec<RunId> {
    let runs = runs(kind, store, track).into_iter();
    runs.filter(|run| !parts.contains(run) && !store.is_written(*run)).collect()
}

/// Begins the part of a lane of a kind over one run of its input track, as a job of the actor.
pub(crate) type Part<H, S> = fn((&Arc<H>, ActorId), TrackRef, (ResultLane, S)) -> Reply<JobId>;

/// A result lane of `kind`: its input track, its number, the runs its parts read and the settings of its newest part.
struct Lane<S> {
    track: TrackId,
    lane: ResultLane,
    parts: Vec<RunId>,
    settings: S,
}

/// The lanes `entries` make up, in the order of their first part.
fn lanes<S: Clone>(entries: &[Entry<S>]) -> Vec<Lane<S>> {
    let mut lanes: Vec<Lane<S>> = Vec::new();
    for entry in entries {
        match lanes.iter_mut().find(|lane| (lane.track, lane.lane) == (entry.input.track, entry.lane)) {
            Some(lane) => {
                lane.parts.push(entry.input.run);
                lane.settings = entry.settings.clone();
            }
            None => lanes.push(Lane {
                track: entry.input.track,
                lane: entry.lane,
                parts: vec![entry.input.run],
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
/// no lane, over a new one beside those the track has (TL-249). With the lane's own settings only the parts it lacks
/// are begun, if it lacks any; else every part anew, and a part of a run gone from the lane is dropped. A run still
/// written other than `input`'s waits. `input`'s part begins first, and its refusal begins none. Answers the job of
/// `input`'s part, else the first begun.
///
/// # Errors
///
/// What `part` answers for `input`, or for the first other run when none began; a refusal of another run's part is
/// logged.
pub(crate) fn start<H: Host, S: Clone + PartialEq>(
    kind: &Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    (input, lane, settings): (TrackRef, Option<ResultLane>, S),
    part: Part<H, S>,
) -> Reply<JobId> {
    let part = |input, settings| part((session, actor), input, settings);
    let session = &**session;
    let store = Arc::clone(session.tapes().captures().store());
    let mut on = runs(kind, &store, input.track);
    on.retain(|run| *run == input.run || !store.is_written(*run));
    if !on.contains(&input.run) {
        on.insert(0, input.run);
    }
    let (number, lane) = lane_of(kind, session, (input.track, lane));
    let lane = lane.filter(|lane| lane.settings == settings);
    let lacking: Vec<RunId> = lane.map_or_else(Vec::new, |lane| {
        let lacking = on.iter().filter(|run| !lane.parts.contains(run));
        lacking.copied().collect()
    });
    let anew = lacking.is_empty();
    let mut others = if anew { on.clone() } else { lacking };
    let asked = others.iter().position(|run| *run == input.run).map(|at| others.remove(at));
    let asked = asked.map(|_| part(input, (number, settings.clone()))).transpose()?;
    if anew {
        let gone = |entry: &Entry<S>| entry.input.track == input.track && entry.lane == number && !on.contains(&entry.input.run);
        drop_where(kind, session, gone);
    }
    let mut begun = asked;
    let mut refused = Vec::new();
    for run in others {
        match part(TrackRef { run, track: input.track }, (number, settings.clone())) {
            Ok(job) => _ = begun.get_or_insert(job),
            Err(error) => refused.push(error),
        }
    }
    let mut refused = refused.into_iter();
    let answer = begun.ok_or_else(|| refused.next().unwrap_or(CallError::Api(SessionError::NotFound)));
    refused.for_each(|error| not_begun(kind, &error));
    answer
}

/// Brings each lane of `kind` in `session` up to the runs on it: drops the part of a run no longer there, and begins
/// with `part` the part of a run placed on it later when the kind's setting computes it at once.
pub(crate) fn fill<H: Host, S: Clone>(kind: &Kind<S>, (session, actor): (&Arc<H>, ActorId), part: Part<H, S>) {
    let part = |input, settings| part((session, actor), input, settings);
    let session = &**session;
    let (store, captures) = store_now(session);
    if captures.store().snapshot().is_err() {
        return;
    }
    let lanes = lanes(locked((kind.results)(session.work())).of(kind, (store, &captures)));
    let on: Vec<(TrackId, Vec<RunId>)> = lanes.iter().map(|lane| (lane.track, runs(kind, captures.store(), lane.track))).collect();
    drop_where(kind, session, |entry| {
        let gone = on.iter().any(|(track, runs)| *track == entry.input.track && !runs.contains(&entry.input.run));
        gone && entry.running.is_none()
    });
    if (kind.added)(&session.analysis()) == AddedRun::Wait {
        return;
    }
    for lane in lanes {
        for run in waiting(kind, captures.store(), lane.track, &lane.parts) {
            if let Err(error) = part(TrackRef { run, track: lane.track }, (lane.lane, lane.settings.clone())) {
                not_begun(kind, &error);
            }
        }
    }
}

/// A part of a lane of `kind` did not begin because of `error`.
fn not_begun<S>(kind: &Kind<S>, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "analysis.part_not_begun",
        "a part of a lane of {job} did not begin: {error}",
        job: str = kind.path,
        error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
    );
}
