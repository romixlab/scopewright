//! `capture.create_tracks`, `append` and `finish` (SCR-1): tracks an agent makes and fills, one run per call.

mod budget;
mod fields;
mod lanes;
mod races;
pub(crate) mod samples;
mod undo;
mod values;

use crate::memory::{MIB, limits, storage};
use crate::project::at;
use crate::session::{name, refused};
use crate::{AGENT, Bench};
use std::time::Duration;
use sw_actors::{Actors, Connection, Joining};
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, Face, LimitError, SessionTime, TapeRun, TimeRange, TrackRef};
use sw_capture_api::{
    Appended, Capture as _, CaptureError, Detail, ItemFilterOwned, ItemQueryOwned, MADE_OPEN_MAX, MADE_VALUES_MAX, MadeItemOwned,
    MadeValueOwned, Measure, NewTrackOwned, NewTracksOwned, TrackFilterOwned, TrackKind,
};
use sw_session_api::{History as _, Project as _, Session as _, TapeInfoOwned, Tapes as _};
use wire_weaver::call::CallError;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::exact_units::Unit;
use ww_si::units::{Ampere, Volt};
use ww_si::ww_numeric::NumericValue;
use ww_si::{AnyQuantityOwned, Nanos, Prefix, SIExprOwned};

/// A second agent, which made no track.
const OTHER: ConnectionId = ConnectionId(2);

/// Session time `nanos`.
fn when(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

/// A track `called` of `kind` in `unit`.
fn track(called: &str, kind: TrackKind, unit: &str) -> NewTrackOwned {
    NewTrackOwned { name: name(called), kind, unit: name(unit), sampled: None }
}

/// `tracks` on the tape named `tape`, else on the gathering one.
fn tracks(tape: Option<&str>, tracks: Vec<NewTrackOwned>) -> NewTracksOwned {
    NewTracksOwned {
        tape: tape.map(|tape| MaxLen::new(tape.to_owned()).expect("a short name")),
        tracks: MaxLen::new(tracks).expect("a few"),
    }
}

/// A quantity of `U`.
fn quantity<U: Unit>(prefix: Prefix, value: f64) -> MadeValueOwned {
    MadeValueOwned::Quantity(AnyQuantityOwned {
        prefix,
        value: NumericValue::F64(value),
        unit: SIExprOwned::from(U::EXPR),
    })
}

pub(crate) fn volts(value: f64) -> MadeValueOwned {
    quantity::<Volt>(Prefix::Unit, value)
}

fn words(text: &str) -> MadeValueOwned {
    MadeValueOwned::Text(MaxLen::new(text.to_owned()).expect("a short text"))
}

/// An item at `nanos` that holds `value`.
pub(crate) fn item(nanos: i64, value: MadeValueOwned) -> MadeItemOwned {
    MadeItemOwned { at: when(nanos), end: None, value }
}

/// The agent makes `asked`; its tracks.
async fn make(bench: &Bench, asked: NewTracksOwned) -> Vec<TrackRef> {
    bench.served.capture().create_tracks(&Bench::agent(), asked).await.expect("made").into_inner()
}

/// The agent makes one track of `kind` in V on the gathering tape.
pub(crate) async fn one(bench: &Bench, kind: TrackKind) -> TrackRef {
    make(bench, tracks(None, vec![track("rail", kind, "V")])).await[0]
}

/// The agent appends `items` to `track`.
pub(crate) async fn append(bench: &Bench, track: TrackRef, items: Vec<MadeItemOwned>) -> Result<Appended, CallError<CaptureError>> {
    append_as(bench, &Bench::agent(), track, items).await
}

async fn append_as(
    bench: &Bench,
    cx: &CallContext,
    track: TrackRef,
    items: Vec<MadeItemOwned>,
) -> Result<Appended, CallError<CaptureError>> {
    bench.served.capture().append(cx, track, MaxLen::new(items).expect("a call's worth")).await
}

/// The tapes of the agent's session.
async fn tapes(bench: &Bench) -> Vec<TapeInfoOwned> {
    bench.served.session().tapes().list(&Bench::agent()).await.expect("the tapes").into_inner()
}

/// The run of `track` with the tape it lies on.
async fn run_of(bench: &Bench, track: TrackRef) -> TapeRun {
    let tapes = tapes(bench).await;
    let tape = tapes
        .iter()
        .find(|tape| tape.runs.iter().any(|run| run.run == track.run))
        .expect("the run is on a tape");
    TapeRun { tape: tape.tape, run: track.run }
}

/// The agent finishes the run of `track`.
pub(crate) async fn finish(bench: &Bench, track: TrackRef) -> Result<(), CallError<CaptureError>> {
    let run = run_of(bench, track).await;
    bench.served.capture().finish(&Bench::agent(), run).await
}

/// The items of `track` in the order of time: when each starts and ends, in ns, and its line.
async fn items(bench: &Bench, track: TrackRef) -> Vec<(i64, Option<i64>, String)> {
    items_as(bench, &Bench::agent(), track).await
}

async fn items_as(bench: &Bench, cx: &CallContext, track: TrackRef) -> Vec<(i64, Option<i64>, String)> {
    let query = ItemQueryOwned {
        track,
        range: TimeRange::new(when(i64::MIN / 2), when(i64::MAX / 2)).expect("a range"),
        filter: ItemFilterOwned { types: MaxLen::default(), text: None, field: None },
        after: None,
        limit: 200,
        detail: Detail::Line,
    };
    let page = bench.served.capture().items(cx, query).await.expect("the items are read");
    page.items
        .iter()
        .map(|item| (item.at.raw(), item.end.map(|end| end.raw()), item.line.to_string()))
        .collect()
}

/// The names of the tracks listed.
async fn listed(bench: &Bench) -> Vec<String> {
    let all = TrackFilterOwned { tape: None, source: None, name: None };
    let page = bench.served.capture().tracks(&Bench::agent(), all, None, 50).await.expect("the tracks are listed");
    page.tracks.iter().map(|info| info.name.to_string()).collect()
}

/// What a refusal without a variant of the area says.
fn said<T>(reply: Result<T, CallError<CaptureError>>) -> String {
    match reply {
        Err(CallError::Common(error)) => format!("{error:?}"),
        Err(CallError::Api(error)) => panic!("an error of the area: {error:?}"),
        Err(other) => panic!("another error: {other:?}"),
        Ok(_) => panic!("the call was not refused"),
    }
}

#[tokio::test(start_paused = true)]
async fn tracks_made_at_once_share_a_run_and_keep_their_order() {
    let bench = Bench::new();
    let asked = vec![
        track("rail", TrackKind::State, "V"),
        track("steps", TrackKind::Spans, ""),
        track("rail", TrackKind::Points, "mA"),
    ];
    let made = make(&bench, tracks(None, asked)).await;
    assert_eq!(made.len(), 3, "a reference for each track");
    assert!(made.iter().all(|track| track.run == made[0].run), "they share a run");
    assert!(made[0].track != made[2].track, "two tracks of one name are two tracks");
    let names = ["rail (index=0, kind=state)", "steps", "rail (index=2, kind=points)"];
    assert_eq!(listed(&bench).await, names, "listed at once, in the order asked for, two of one name told apart");
    let tapes = tapes(&bench).await;
    let [tape] = tapes.as_slice() else { panic!("one tape: {tapes:?}") };
    assert_eq!(tape.runs.len(), 1, "one run on the gathering tape");
}

#[tokio::test(start_paused = true)]
async fn a_tape_is_found_by_its_name_or_made() {
    let bench = Bench::new();
    let sweep = || tracks(Some("sweep"), vec![track("rail", TrackKind::State, "V")]);
    let first = make(&bench, sweep()).await[0];
    let second = make(&bench, sweep()).await[0];
    assert_ne!(first.run, second.run, "each call makes a run");
    assert_eq!(run_of(&bench, first).await.tape, run_of(&bench, second).await.tape, "both lie on the one tape");
    let gathered = one(&bench, TrackKind::State).await;
    let tapes = tapes(&bench).await;
    let mut named: Vec<_> = tapes.iter().map(|tape| (tape.name.as_str() == "sweep", tape.runs.len())).collect();
    named.sort_unstable();
    assert_eq!(named, [(false, 1), (true, 2)], "the gathering tape is another one");
    assert_ne!(
        run_of(&bench, gathered).await.tape,
        run_of(&bench, first).await.tape,
        "no name takes the gathering tape"
    );
}

#[tokio::test(start_paused = true)]
async fn an_empty_list_a_blank_name_a_grid_and_an_unknown_unit_are_refused() {
    let bench = Bench::new();
    let agent = Bench::agent();
    let capture = bench.served.capture();
    let good = || track("rail", TrackKind::State, "V");
    let why = said(capture.create_tracks(&agent, tracks(None, Vec::new())).await);
    assert!(why.contains("no track"), "an empty list: {why}");
    let why = said(capture.create_tracks(&agent, tracks(None, vec![good(), track(" ", TrackKind::State, "V")])).await);
    assert!(why.contains("track 2") && why.contains("name"), "a blank name, with its track: {why}");
    let why = said(
        capture
            .create_tracks(&agent, tracks(None, vec![good(), good(), track("x", TrackKind::State, "furlongz")]))
            .await,
    );
    assert!(why.contains("track 3") && why.contains("furlongz"), "a unit nobody can read, with its track: {why}");
    let why = said(capture.create_tracks(&agent, tracks(None, vec![track("heat", TrackKind::Grid, "")])).await);
    assert!(why.contains("track 1") && why.contains("grid"), "a grid has no items to append: {why}");
    let why = said(capture.create_tracks(&agent, tracks(Some("  "), vec![good()])).await);
    assert!(why.contains("tape name"), "a blank tape name: {why}");
    assert!(tapes(&bench).await.is_empty(), "a refused call makes nothing");
}

#[tokio::test(start_paused = true)]
async fn items_are_appended_in_order_of_time_or_not_at_all() {
    let bench = Bench::new();
    let rail = one(&bench, TrackKind::State).await;
    let appended = append(&bench, rail, vec![item(10, volts(1.0)), item(20, volts(2.0)), item(20, volts(2.5))])
        .await
        .expect("in order");
    assert_eq!(
        (appended.track, appended.items.get()),
        (rail, 3),
        "the track and how many it holds; two may share a time"
    );

    let late = append(&bench, rail, vec![item(30, volts(3.0)), item(19, volts(0.0))]).await;
    assert_eq!(refused(late), Some(CaptureError::OutOfOrder), "an item before the last of its call");
    let late = append(&bench, rail, vec![item(5, volts(0.0))]).await;
    assert_eq!(refused(late), Some(CaptureError::OutOfOrder), "an item before the last of the track");
    let lines = [(10, "1 V"), (20, "2 V"), (20, "2.5 V")];
    let read: Vec<_> = items(&bench, rail).await.into_iter().map(|(at, _, line)| (at, line)).collect();
    assert_eq!(read, lines.map(|(at, line)| (at, line.to_owned())), "a refused call writes none of its items");
}

#[tokio::test(start_paused = true)]
async fn a_call_takes_1024_items_and_no_more() {
    let bench = Bench::new();
    let rail = one(&bench, TrackKind::State).await;
    let many = |count: usize| (0..count).zip(0_i64..).map(|(_, at)| item(at, volts(1.0))).collect::<Vec<_>>();
    let appended = append(&bench, rail, many(MADE_VALUES_MAX)).await.expect("a full call");
    assert_eq!((MADE_VALUES_MAX, appended.items.get()), (1024, 1024), "a full call is written");
    let more: Result<MaxLen<Vec<MadeItemOwned>, MADE_VALUES_MAX>, _> = MaxLen::new(many(MADE_VALUES_MAX + 1));
    assert!(more.is_err(), "one more is not even a call");
}

#[tokio::test(start_paused = true)]
async fn two_tracks_are_filled_in_turns() {
    let bench = Bench::new();
    let made = make(
        &bench,
        tracks(None, vec![track("volts", TrackKind::State, "V"), track("log", TrackKind::Points, "")]),
    )
    .await;
    let [volt, log] = made.as_slice() else {
        panic!("two tracks: {made:?}")
    };
    for turn in 1..=3_i64 {
        append(&bench, *volt, vec![item(turn * 100, volts(1.0))]).await.expect("in order");
        let told = append(&bench, *log, vec![item(turn * 10, words("step"))])
            .await
            .expect("in the order of its own track");
        assert_eq!(told.items.get(), turn.unsigned_abs(), "each track counts its own");
    }
    assert_eq!(items(&bench, *volt).await.len(), 3, "the numbers");
    assert_eq!(items(&bench, *log).await.len(), 3, "the texts");
}

#[tokio::test(start_paused = true)]
async fn a_quantity_converts_to_the_unit_of_the_track() {
    let bench = Bench::new();
    let rail = one(&bench, TrackKind::State).await;
    append(&bench, rail, vec![item(1, quantity::<Volt>(Prefix::Milli, 500.0))])
        .await
        .expect("a voltage");
    assert_eq!(items(&bench, rail).await[0].2, "0.5 V", "500 mV on a track in V");
    let why = said(append(&bench, rail, vec![item(2, quantity::<Ampere>(Prefix::Milli, 5.0))]).await);
    assert!(why.contains("mA does not convert to V"), "both units are named: {why}");
    let plain = make(&bench, tracks(None, vec![track("count", TrackKind::State, "")])).await[0];
    let why = said(append(&bench, plain, vec![item(2, volts(5.0))]).await);
    assert!(
        why.contains("V does not convert to a plain number"),
        "a track without a unit holds plain numbers: {why}"
    );
}

#[tokio::test(start_paused = true)]
async fn nan_and_infinity_are_refused() {
    let bench = Bench::new();
    let rail = one(&bench, TrackKind::State).await;
    for value in [f64::NAN, f64::INFINITY] {
        let reply = append(&bench, rail, vec![item(1, volts(1.0)), item(2, volts(value))]).await;
        assert_eq!(refused(reply), Some(CaptureError::WrongValue), "{value} is no value");
    }
    assert!(items(&bench, rail).await.is_empty(), "none of either call is written");
}

#[tokio::test(start_paused = true)]
async fn a_text_fits_events_and_states_and_an_end_fits_spans() {
    let bench = Bench::new();
    for (kind, takes_text, takes_end) in [
        (TrackKind::Points, true, false),
        (TrackKind::State, true, false),
        (TrackKind::Spans, false, true),
    ] {
        let made = one(&bench, kind).await;
        let text = append(&bench, made, vec![item(1, words("boot"))]).await;
        assert_eq!(text.is_ok(), takes_text, "a text on {kind:?}: {text:?}");
        let end = append(&bench, made, vec![MadeItemOwned { end: Some(when(9)), ..item(2, volts(1.0)) }]).await;
        assert_eq!(end.is_ok(), takes_end, "an end on {kind:?}: {end:?}");
        let fault = if takes_text { end } else { text };
        assert_eq!(refused(fault), Some(CaptureError::WrongValue), "what does not fit {kind:?} is a wrong value");
    }
}

#[tokio::test(start_paused = true)]
async fn a_span_keeps_its_end_and_does_not_end_before_it_starts() {
    let bench = Bench::new();
    let steps = one(&bench, TrackKind::Spans).await;
    append(&bench, steps, vec![MadeItemOwned { end: Some(when(9)), ..item(2, volts(1.0)) }])
        .await
        .expect("a span");
    let read = items(&bench, steps).await;
    assert_eq!((read[0].0, read[0].1), (2, Some(9)), "it lies from its start to its end");
    let backward = append(&bench, steps, vec![MadeItemOwned { end: Some(when(3)), ..item(4, volts(1.0)) }]).await;
    assert_eq!(refused(backward), Some(CaptureError::WrongValue), "a span that ends before it starts");
}

#[tokio::test(start_paused = true)]
async fn only_the_actor_that_made_the_tracks_fills_and_finishes_them() {
    let bench = Bench::new();
    other_arrives(bench.commands.actors());
    let rail = one(&bench, TrackKind::State).await;
    let run = run_of(&bench, rail).await;
    for cx in [CallContext::local().with_connection(OTHER), Bench::person()] {
        let reply = append_as(&bench, &cx, rail, vec![item(1, volts(1.0))]).await;
        assert!(matches!(reply, Err(CallError::Denied(_))), "another actor does not append: {reply:?}");
        let reply = bench.served.capture().finish(&cx, run).await;
        assert!(matches!(reply, Err(CallError::Denied(_))), "another actor does not finish: {reply:?}");
    }
    append(&bench, rail, vec![item(1, volts(1.0))]).await.expect("its maker still fills it");
}

#[tokio::test(start_paused = true)]
async fn a_finished_run_takes_no_more() {
    let bench = Bench::new();
    let rail = one(&bench, TrackKind::State).await;
    append(&bench, rail, vec![item(1, volts(1.0))]).await.expect("open");
    finish(&bench, rail).await.expect("its maker finishes it");
    assert_eq!(
        refused(append(&bench, rail, vec![item(2, volts(1.0))]).await),
        Some(CaptureError::NotMade),
        "it ended"
    );
    assert_eq!(refused(finish(&bench, rail).await), Some(CaptureError::NotMade), "it ends once");
    let tapes = tapes(&bench).await;
    assert!(tapes[0].runs[0].end.is_some(), "its tape tells when it ended");
    assert_eq!(items(&bench, rail).await, [(1, None, "1 V".to_owned())], "its items still read");
}

#[tokio::test(start_paused = true)]
async fn a_run_ends_when_its_actor_leaves() {
    let bench = Bench::new();
    let rail = one(&bench, TrackKind::State).await;
    assert!(tapes(&bench).await[0].runs[0].end.is_none(), "it is open");
    bench.commands.actors().leave(AGENT);
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    let run = tapes
        .iter()
        .flat_map(|tape| tape.runs.iter())
        .find(|run| run.run == rail.run)
        .expect("the run stays");
    assert!(run.end.is_some(), "it ended with its actor");
}

#[tokio::test(start_paused = true)]
async fn an_append_after_the_session_closed_says_the_run_ended() {
    let bench = Bench::new();
    let person = Bench::person();
    let session = bench.served.session();
    let b = session.new(&person, name("bench B")).await.expect("room for one more");
    session.attach(&Bench::agent(), b).await.expect("an open session");
    let rail = one(&bench, TrackKind::State).await;
    session.project().discard_and_close(&person).await.expect("closed");
    let nowhere = append(&bench, rail, vec![item(1, volts(1.0))]).await;
    assert_eq!(refused(nowhere), None, "no project is guessed for it");
    bench.agent_to_front().await;
    assert_eq!(
        refused(append(&bench, rail, vec![item(1, volts(1.0))]).await),
        Some(CaptureError::NotMade),
        "its session is gone"
    );
}

#[tokio::test(start_paused = true)]
async fn an_undo_takes_the_tracks_back_and_a_redo_brings_them_again() {
    let bench = Bench::new();
    let agent = Bench::agent();
    let session = bench.served.session();
    let rail = one(&bench, TrackKind::State).await;
    append(&bench, rail, vec![item(1, volts(1.0))]).await.expect("open");
    session.history().undo(&agent).await.expect("the agent's own entry");
    assert!(tapes(&bench).await.is_empty(), "the run is gone with its tape");
    assert_eq!(
        refused(append(&bench, rail, vec![item(2, volts(1.0))]).await),
        Some(CaptureError::NotMade),
        "it takes no more"
    );
    session.history().redo(&agent).await.expect("the entry undone");
    let tapes = tapes(&bench).await;
    let runs: Vec<_> = tapes.iter().flat_map(|tape| tape.runs.iter()).map(|run| (run.run, run.end.is_some())).collect();
    assert_eq!(runs, [(rail.run, true)], "the run is back, ended");
}

#[tokio::test(start_paused = true)]
async fn an_undo_leaves_the_other_runs_of_the_tape() {
    let bench = Bench::new();
    let first = one(&bench, TrackKind::State).await;
    finish(&bench, first).await.expect("its maker finishes it");
    let second = one(&bench, TrackKind::State).await;
    let runs = |tapes: Vec<TapeInfoOwned>| tapes.iter().flat_map(|tape| tape.runs.iter()).map(|run| run.run).collect::<Vec<_>>();
    assert_eq!(runs(tapes(&bench).await), [first.run, second.run], "both on the gathering tape");
    bench.served.session().history().undo(&Bench::agent()).await.expect("the second");
    assert_eq!(runs(tapes(&bench).await), [first.run], "the first stays");
    bench.served.session().history().undo(&Bench::agent()).await.expect("the first");
    assert!(tapes(&bench).await.is_empty(), "both are gone");
}

#[tokio::test(start_paused = true)]
async fn the_tracks_save_with_the_project_and_fill_on_over_a_save() {
    let bench = Bench::on_files();
    let person = Bench::person();
    let session = bench.served.session();
    let file = bench.root.path().join("made.wwt");
    session.project().save_as(&person, at(&file)).await.expect("an empty project saves");
    let rail = one(&bench, TrackKind::State).await;
    append(&bench, rail, vec![item(1, volts(1.0))]).await.expect("open");
    session.project().save(&person).await.expect("saved in place");
    let appended = append(&bench, rail, vec![item(2, volts(2.0))]).await.expect("a save does not end the run");
    assert_eq!(appended.items.get(), 2, "it goes on where it was");
    finish(&bench, rail).await.expect("its maker finishes it");
    session.project().save(&person).await.expect("saved again");
    session.project().close(&person).await.expect("nothing left to save");

    session.open(&person, at(&file)).await.expect("the project opens again");
    let tapes = session.tapes().list(&person).await.expect("the tapes");
    let runs: Vec<_> = tapes.iter().flat_map(|tape| tape.runs.iter()).map(|run| run.run).collect();
    assert_eq!(runs, [rail.run], "the run came back with its project");
    let lines: Vec<_> = items_as(&bench, &person, rail).await.into_iter().map(|(_, _, line)| line).collect();
    assert_eq!(lines, ["1 V", "2 V"], "its items read as before");
}

#[tokio::test(start_paused = true)]
async fn made_tracks_keep_their_names_kinds_and_order_when_opened_again() {
    let bench = Bench::on_files();
    let person = Bench::person();
    let session = bench.served.session();
    let kinds = [TrackKind::Series, TrackKind::State, TrackKind::Spans, TrackKind::Points];
    let asked = ["volts", "mode", "steps", "log"]
        .into_iter()
        .zip(kinds)
        .map(|(name, kind)| NewTrackOwned {
            sampled: (kind == TrackKind::Series).then(|| samples::sampled(0, "1 ms", 1)),
            ..track(name, kind, "")
        })
        .collect();
    let made = make(&bench, tracks(None, asked)).await;
    let told = async || {
        let all = TrackFilterOwned { tape: None, source: None, name: None };
        let page = bench.served.capture().tracks(&person, all, None, 50).await.expect("the tracks are listed");
        page.tracks.iter().map(|info| (info.track, info.name.to_string(), info.kind)).collect::<Vec<_>>()
    };
    let expected: Vec<_> = made.iter().zip(["volts", "mode", "steps", "log"]).zip(kinds).collect();
    let expected: Vec<_> = expected.into_iter().map(|((track, name), kind)| (*track, name.to_owned(), kind)).collect();
    assert_eq!(told().await, expected, "while they are filled");
    let file = bench.root.path().join("kinds.wwt");
    session.project().save_as(&person, at(&file)).await.expect("saved");
    assert_eq!(told().await, expected, "after a save ended their run");
    session.project().close(&person).await.expect("nothing left to save");
    session.open(&person, at(&file)).await.expect("the project opens again");
    assert_eq!(told().await, expected, "in the project opened again");
}

#[tokio::test(start_paused = true)]
async fn at_most_32_runs_are_open_at_once() {
    let bench = Bench::new();
    let mut made = Vec::new();
    for _ in 0..MADE_OPEN_MAX {
        made.push(one(&bench, TrackKind::State).await);
    }
    let one_more = || tracks(None, vec![track("rail", TrackKind::State, "V")]);
    let reply = bench.served.capture().create_tracks(&Bench::agent(), one_more()).await;
    let limit = CaptureError::Limit { limit: LimitError::TooMany { max: 32 } };
    assert_eq!(refused(reply), Some(limit), "one more is refused");
    finish(&bench, made[0]).await.expect("its maker finishes one");
    bench
        .served
        .capture()
        .create_tracks(&Bench::agent(), one_more())
        .await
        .expect("a finished run makes room");
}

/// A second agent arrives on the connection [OTHER].
fn other_arrives(actors: &Actors) {
    let joining = Joining {
        name: "codex",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    actors.join(Connection(OTHER.0), &joining, when(0)).expect("a second agent");
}

#[tokio::test(start_paused = true)]
async fn a_run_is_finished_on_its_own_tape_only() {
    let bench = Bench::new();
    let rail = one(&bench, TrackKind::State).await;
    let other = make(&bench, tracks(Some("sweep"), vec![track("rail", TrackKind::State, "V")])).await[0];
    let wrong = TapeRun { tape: run_of(&bench, other).await.tape, run: rail.run };
    let reply = bench.served.capture().finish(&Bench::agent(), wrong).await;
    assert_eq!(refused(reply), Some(CaptureError::NotMade), "the other tape has no such run");
    append(&bench, rail, vec![item(1, volts(1.0))]).await.expect("the run goes on");
    finish(&bench, rail).await.expect("it ends on its own tape");
}

/// The rate of `track` between two times in seconds: items per second to 9 digits, and what it covers.
async fn rate(bench: &Bench, track: TrackRef, from: i64, to: i64) -> (f64, TimeRange) {
    let range = seconds(from, to);
    let measured = bench.served.capture().measure(&Bench::agent(), track, range, Measure::Rate).await;
    let measured = measured.expect("a rate");
    ((measured.value.value.to_f64() * 1e9).round() / 1e9, measured.range)
}

/// Nanoseconds in a second.
const SECOND: i64 = 1_000_000_000;

fn seconds(from: i64, to: i64) -> TimeRange {
    TimeRange::new(when(from * SECOND), when(to * SECOND)).expect("a range")
}

#[tokio::test(start_paused = true)]
async fn a_rate_goes_by_the_times_the_items_were_given() {
    let bench = Bench::new();
    tokio::time::advance(Duration::from_secs(10)).await;
    let past = one(&bench, TrackKind::State).await;
    let told = (0..10).map(|at| item(at * SECOND, volts(1.0))).collect();
    append(&bench, past, told).await.expect("in order");
    let over_nine = (1.111_111_111, seconds(0, 9));
    assert_eq!(rate(&bench, past, 0, 11).await, over_nine, "ten items told of the 9 s before the run");
    assert_eq!(rate(&bench, past, 0, 10).await, over_nine, "over a range that ends as the run begins");

    let live = one(&bench, TrackKind::State).await;
    tokio::time::advance(Duration::from_secs(5)).await;
    append(&bench, live, (11..14).map(|at| item(at * SECOND, volts(1.0))).collect())
        .await
        .expect("in order");
    finish(&bench, live).await.expect("its maker finishes it");
    assert_eq!(
        rate(&bench, live, 0, 100).await,
        (0.6, seconds(10, 15)),
        "items in the run's time: as long as the run"
    );
}

#[tokio::test(start_paused = true)]
async fn a_script_stops_before_the_session_memory_is_full() {
    let bench = Bench::in_memory_within(limits(MIB));
    let log = make(&bench, tracks(None, vec![track("log", TrackKind::Points, "")])).await[0];
    let mut noise = 1_u64;
    let mut line = || {
        // letters without a pattern, which do not pack
        let letters = (0..256).map(|_| {
            noise = noise.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            char::from(b'a' + u8::try_from((noise >> 33) % 26).expect("a letter"))
        });
        letters.collect::<String>()
    };
    let mut kept = 0_u64;
    let why = loop {
        let at = i64::try_from(kept).expect("few");
        let batch = (0..64).map(|nth| item(at + nth, words(&line()))).collect();
        match append(&bench, log, batch).await {
            Ok(appended) => kept = appended.items.get(),
            Err(error) => break error,
        }
        assert!(kept < 64_000, "it went past 1 MiB: {:?}", storage(&bench).await);
    };
    assert!(matches!(why, CallError::Unavailable(_)), "refused before the store is full: {why:?}");
    assert!(kept > 0, "it took what fits");
    assert!(!storage(&bench).await.full, "a recording beside it would go on: {:?}", storage(&bench).await);
    let held = bench.served.capture().summary(&Bench::agent(), log, None).await.expect("a summary");
    assert_eq!(held.items.get(), kept, "the refused call wrote none of its items");
}
