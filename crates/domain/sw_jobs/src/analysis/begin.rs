//! Results of one kind over one run, begun together as one job: a part of each lane named, all or none.

use super::added::Added;
use super::run::{Job, Part, spawn};
use super::{Entry, Kind, Producer, Results, Window, close, failed, keep, nonce_of, retire, room, span, store_now};
use crate::jobs::{Ended, Stop};
use crate::work::{Host, Reply, locked};
use std::sync::Arc;
use sw_analyses_api::ResultLane;
use sw_api_types::{ActorId, LimitError, RunId, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::RunOptions;
use sw_capture::{Captures, TickSpan};
use sw_session_api::{JobId, SessionError};
use wire_weaver::call::{CallError, Error};

/// A result lane as a part of it is begun: its number, the span it covers alone and its settings.
pub(crate) type On<S> = (ResultLane, Option<TimeRange>, S);

/// Results begun as one job.
pub(crate) struct Begun {
    /// The job that writes them.
    pub(crate) job: JobId,
    /// The track of each, in the order they were asked for.
    pub(crate) outputs: Vec<TrackRef>,
}

/// Runs `kind` over `input` on each lane of `on` as one job of `actor`, in place of those lanes' results before, each
/// of which shows until its new one does where the settings are the same (TL-330):
/// `begin` begins a lane's producer in the session's captures, its run written with the options given, over the window
/// given, and names the result's track. A lane over a span reads and shows that span of `input` alone (TL-255). One
/// that does not begin takes back those before it.
///
/// # Errors
///
/// [span::uncovered] for a span that covers none of `input`'s run; what `begin` answers; the limit of results or jobs;
/// unavailable once scripts and agents added what they may, for one of them.
pub(crate) fn start_all<H: Host, S: PartialEq + Send + 'static, P: Producer>(
    kind: &'static Kind<S>,
    (session, actor): (&Arc<H>, ActorId),
    (input, on): (TrackRef, Vec<On<S>>),
    begin: impl Fn(&Captures, RunOptions, Window, &On<S>) -> Reply<(P, TrackId)>,
) -> Reply<Begun> {
    let (store, captures) = store_now(&**session);
    let lanes: Vec<ResultLane> = on.iter().map(|on| on.0).collect();
    room(kind, &mut locked((kind.results)(session.work())), (store, &captures), (input, &lanes))?;
    let mut entries = Vec::with_capacity(on.len());
    let mut parts = Vec::with_capacity(on.len());
    for on in on {
        match one(kind, (&**session, &captures, actor), (input, on), &begin) {
            Ok((entry, part)) => {
                entries.push(entry);
                parts.push(part);
            }
            Err(error) => {
                take_back(kind, &captures, parts);
                return Err(error);
            }
        }
    }
    let Ok((job, stop)) = session.work().jobs().start(kind.path, actor, kind.phase) else {
        take_back(kind, &captures, parts);
        return Err(CallError::Api(SessionError::Limit {
            limit: LimitError::TooMany { max: sw_session_api::JOBS_MAX as u32 },
        }));
    };
    for entry in &mut entries {
        entry.job = Some(job);
    }
    let outputs = entries.iter().map(|entry| entry.output).collect();
    let (going, anew) = match put(kind, &mut locked((kind.results)(session.work())), (store, &captures), (input, entries)) {
        Ok(replaced) => replaced,
        Err(full) => {
            take_back(kind, &captures, parts);
            session.work().jobs().end(job, Ended::Cancelled);
            return Err(full);
        }
    };
    // before a replaced one goes: a reader whose input is gone would go with it
    for replaced in anew {
        session.work().over(replaced);
    }
    for old in &going {
        retire(&**session, &captures, old);
    }
    spawn(kind, (session, actor), captures, Job { id: job, stop, input, parts });
    Ok(Begun { job, outputs })
}

/// Begins the producer of one lane over `input`: its entry, of no job yet, and its part of the job.
fn one<H: Host, S: PartialEq, P: Producer>(
    kind: &Kind<S>,
    (session, captures, actor): (&H, &Captures, ActorId),
    (input, on): (TrackRef, On<S>),
    begin: impl Fn(&Captures, RunOptions, Window, &On<S>) -> Reply<(P, TrackId)>,
) -> Reply<(Entry<S>, Part<P>)> {
    let window = span::window(session, captures, input, on.1).ok_or_else(span::uncovered)?;
    let nonce = nonce_of(session, captures, input)?;
    let storage = keep::storage(kind, session, captures, input);
    let added = Added::begun(session, actor).map_err(|full| Error::unavailable(full.to_string()))?;
    let options = RunOptions { nonce, storage, ..RunOptions::deterministic() };
    let (mut producer, track) = begin(captures, options, window, &on)?;
    let (lane, span, settings) = on;
    // over the result before, an empty one would hide it: the job shows it once it holds something
    let replaces = replaces(kind, session, captures, (input, lane, &settings));
    if !replaces && let Err(error) = producer.show() {
        failed(kind, &error);
        close(kind, captures, producer, true);
        return Err(Error::internal(error.to_string()).into());
    }
    let stop = Stop::default();
    let entry = Entry {
        input,
        read: input.run,
        lane,
        settings,
        span,
        job: None,
        output: TrackRef { run: producer.run(), track },
        written: 0,
        running: Some(stop.clone()),
        kept: false,
        before: Vec::new(),
        refused: false,
    };
    let whole = span.is_none().then_some(window.range);
    Ok((
        entry,
        Part {
            producer,
            stop,
            whole,
            until: window.read.map(TickSpan::end),
            added,
        },
    ))
}

/// Whether a result over `input` on `lane` is to take the place of one with the same settings, over whichever span, which
/// shows until the new one does ([Entry::hold]).
fn replaces<H: Host, S: PartialEq>(
    kind: &Kind<S>,
    session: &H,
    captures: &Captures,
    (input, lane, settings): (TrackRef, ResultLane, &S),
) -> bool {
    let mut list = locked((kind.results)(session.work()));
    let mut entries = list.of(kind, (session.store(), captures)).iter();
    entries.any(|old| (old.input, old.lane) == (input, lane) && old.settings == *settings)
}

/// Closes and drops the runs of `parts`, whose job does not begin.
fn take_back<S, P: Producer>(kind: &Kind<S>, captures: &Captures, parts: Vec<Part<P>>) {
    for part in parts {
        close(kind, captures, part.producer, true);
    }
}

/// The results new ones take the place of: those that go now, and the run of each with the one written in its place.
type Replaced<S> = (Vec<Entry<S>>, Vec<(RunId, RunId)>);

/// Lists `new`, entries over `input`, each in place of the result of its lane, which it holds until it shows
/// ([Entry::hold]).
fn put<S: PartialEq>(
    kind: &Kind<S>,
    list: &mut Results<S>,
    store: (u64, &Captures),
    (input, new): (TrackRef, Vec<Entry<S>>),
) -> Reply<Replaced<S>> {
    let lanes: Vec<ResultLane> = new.iter().map(|entry| entry.lane).collect();
    room(kind, list, store, (input, &lanes))?;
    let entries = list.of(kind, store);
    let (mut going, mut anew) = (Vec::new(), Vec::new());
    for mut entry in new {
        let old: Vec<Entry<S>> = entries.extract_if(.., |e| e.input == input && e.lane == entry.lane).collect();
        anew.extend(old.iter().map(|old| (old.output.run, entry.output.run)));
        going.extend(entry.hold(old));
        entries.push(entry);
    }
    Ok((going, anew))
}
