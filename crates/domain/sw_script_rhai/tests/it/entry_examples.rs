//! The examples for the timeline: each does at its place what its first lines say.
//!
//! The two that drive the dongle run through the gate at the mock, until a stop as play makes it at the end of a stretch.
//! The others run on a [FakeHost], whose answers the test gives. That each checks clean is tested with all examples.

use crate::gate::{Bench, person};
use std::path::PathBuf;
use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_script::{Args, FakeHost, Fault, FaultKind, HostError, Op, Steps, Value};
use sw_script_api::{ScriptRunId, ScriptRunStateOwned};
use ww_quantity::parse_quantity;
use ww_si::Nanos;

/// The text of the example `name`.
fn example(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../sw_script/examples/{name}.rhai"));
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{} is read: {error}", path.display()))
}

// ---- on the dongle ----

/// Starts the example `name`, which holds something until it is stopped, and waits until it said `line`.
#[track_caller]
fn holding(bench: &Bench, name: &str, line: &str) -> ScriptRunId {
    let run = bench.start(&person(), &example(name), true).expect("it starts");
    bench.until(|| bench.lines(run).iter().any(|said| said == line).then_some(()));
    run
}

/// The message of the error that ended the example `name`.
#[track_caller]
fn failure(bench: &Bench, name: &str) -> String {
    let run = bench.start(&person(), &example(name), true).expect("it starts");
    match bench.ended(run).state {
        ScriptRunStateOwned::Failed { error } => error.message.to_string(),
        other => panic!("{name} fails: {other:?}"),
    }
}

#[test]
fn the_supply_is_on_until_play_leaves_the_stretch() {
    let bench = Bench::new();
    let run = holding(&bench, "entry_supply", "the supply is on");
    assert!(bench.vbus_mode().contains("ForceOn"), "{}", bench.vbus_mode());
    bench.stop(run);
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Stopped);
    assert_eq!(bench.lines(run).last().map(String::as_str), Some("the supply is off"), "its on_end ran");
    assert_eq!(bench.vbus_mode(), "ForceOff");
}

#[test]
fn a_supply_that_trips_ends_the_script_and_goes_off() {
    let bench = Bench::new();
    bench.mock.with(|state| state.faults.vbus_trips = true);
    let message = failure(&bench, "entry_supply");
    assert!(message.contains("the supply did not come on"), "{message}");
    assert_eq!(bench.vbus_mode(), "ForceOff");
}

#[test]
fn a_bench_step_waits_for_its_voltage_and_holds_it() {
    let bench = Bench::new();
    bench.mock.with(|state| state.vio_settle_reads = 2);
    let run = holding(&bench, "entry_bench_step", "VIO is at 3.3 V");
    assert_eq!(bench.mock.look(|state| state.vio_mv), 3_300, "it holds the voltage");
    bench.stop(run);
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Stopped);
    assert_eq!(bench.mock.look(|state| state.vio_mv), 0, "VIO is off again");
}

#[test]
fn a_bench_step_fails_when_its_voltage_does_not_come() {
    let bench = Bench::new();
    // more reads than the script makes
    bench.mock.with(|state| state.vio_settle_reads = 1_000);
    assert_eq!(failure(&bench, "entry_bench_step"), "VIO did not reach 3.3 V within 1 s");
    assert_eq!(bench.mock.look(|state| state.vio_mv), 0, "VIO is off again");
}

// ---- on a host whose answers the test gives ----

pub(crate) fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

pub(crate) fn map<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Map(fields.map(|(name, value)| (name.to_owned(), value)).into())
}

fn at(ms: i64) -> Value {
    Value::Time(SessionTime::new(Nanos::new(ms * 1_000_000)))
}

/// The time `ms` as what a call takes to point at it.
fn time_target(ms: i64) -> Value {
    map([("Time", at(ms))])
}

/// Runs the example `name` on `host`.
fn run(name: &str, host: &Arc<FakeHost>) -> Result<(), Fault> {
    crate::run(&example(name), host)
}

/// The arguments of each call of `path`, in order.
pub(crate) fn calls_of(host: &FakeHost, path: &str) -> Vec<Vec<Value>> {
    let calls = host.calls().into_iter().filter(|call| call.path == path);
    calls
        .filter_map(|call| match call.op {
            Op::Call(Args::Positional(args)) => Some(args),
            _ => None,
        })
        .collect()
}

/// An item at `ms` with the line `line`.
fn item(ms: i64, line: &str) -> Value {
    map([("at", at(ms)), ("line", text(line))])
}

/// Answers `capture.tracks` with `tracks`, each with whether it still records.
fn tracks(host: &FakeHost, tracks: &[(&str, bool)]) {
    let tracks = tracks.iter().map(|(track, open)| map([("track", text(track)), ("open", Value::Flag(*open))]));
    host.answer("capture.tracks", Ok(map([("tracks", Value::List(tracks.collect())), ("next", Value::Unit)])));
}

/// Answers `scripts.entries.here` with `place`.
fn stands_at(host: &FakeHost, place: Value) {
    host.answer("scripts.entries.here", Ok(map([("place", place), ("started_speed", Value::Integer(1))])));
}

#[test]
fn a_moment_is_marked_with_the_latest_value_before_it() {
    let host = Arc::new(FakeHost::default());
    stands_at(&host, map([("Moment", at(5_000))]));
    tracks(&host, &[("first", false), ("second", false), ("later", true)]);
    for answer in [item(1_000, "0.1 A"), item(4_900, "0.12 A"), Value::Unit] {
        host.answer("capture.value_at", Ok(answer));
    }
    run("entry_mark", &host).expect("it runs");
    let asked = calls_of(&host, "capture.value_at");
    assert_eq!(asked.len(), 3, "each recording is asked");
    assert_eq!(asked[1], [text("second"), at(5_000)], "for its value at the moment");
    let marks = calls_of(&host, "view.mark");
    assert_eq!(marks, [[time_target(5_000), text("current 0.12 A"), text("Note")]]);
}

#[test]
fn a_mark_needs_a_moment_and_a_value() {
    let host = Arc::new(FakeHost::default());
    let fault = run("entry_mark", &host).expect_err("it was started by hand");
    assert!(fault.message.contains("put it there"), "{}", fault.message);

    stands_at(&host, map([("Moment", at(5_000))]));
    tracks(&host, &[]);
    let fault = run("entry_mark", &host).expect_err("nothing was recorded");
    assert!(fault.message.contains("was not recorded"), "{}", fault.message);
    assert!(calls_of(&host, "view.mark").is_empty(), "it marks nothing");
}

/// A node of the arrangement that is a tile.
fn tile(number: i64, title: &str) -> Value {
    map([("is", map([("Tile", map([("tile", Value::Integer(number)), ("title", text(title))]))]))])
}

#[test]
fn a_stretch_shows_its_tile_and_takes_its_caption_away() {
    let host = Arc::new(FakeHost::default());
    let nodes = vec![map([("is", text("Row"))]), tile(1, "Timeline"), tile(2, "Event table")];
    host.answer("layouts.tiles.get", Ok(Value::List(nodes)));
    // enough to reach the wait at its end, where play would stop it
    host.stop_after(Steps::new(10_000));
    let fault = run("entry_layout", &host).expect_err("it holds until it is stopped");
    assert_eq!(fault.kind, FaultKind::Stopped, "{}", fault.message);

    let share = Value::quantity(parse_quantity("60 %", None).expect("a share"));
    let shares = Value::List(vec![map([("share", share), ("tile", Value::Integer(2))])]);
    let steps = Value::List(vec![map([("Front", Value::Integer(2))]), map([("Shares", map([("shares", shares)]))])]);
    assert_eq!(calls_of(&host, "layouts.tiles.arrange"), [[steps]], "once: nothing puts the tiles back here");
    let captions = calls_of(&host, "view.caption");
    assert_eq!(captions.len(), 2, "{captions:?}");
    assert_ne!(captions[0], [text("")], "first the caption");
    assert_eq!(captions[1], [text("")], "then none: its on_end ran");
}

#[test]
fn a_stretch_without_its_tile_says_so() {
    let host = Arc::new(FakeHost::default());
    host.answer("layouts.tiles.get", Ok(Value::List(vec![tile(1, "Timeline")])));
    let fault = run("entry_layout", &host).expect_err("no table is open");
    assert_eq!(fault.message, "no tile with the title Event table is open");
    assert!(calls_of(&host, "view.caption").is_empty(), "it shows no caption");
}

/// Answers the next waits of the trigger with an item for each of `found`.
fn waits(host: &FakeHost, found: &[(i64, &str)]) {
    for (ms, line) in found {
        host.answer("capture.wait_item", Ok(map([("Item", item(*ms, line))])));
    }
}

#[test]
fn a_dip_is_marked_and_told_only_when_the_trigger_may_fire() {
    let host = Arc::new(FakeHost::default());
    tracks(&host, &[("old", false), ("current", true)]);
    waits(&host, &[(1_000, "0.2 A")]);
    host.answer("capture.wait_item", Ok(map([("TimedOut", map([("until", at(61_000))]))])));
    waits(&host, &[(62_000, "0.04 A"), (63_000, "0.2 A"), (64_000, "0.03 A")]);
    host.answer("capture.wait_item", Ok(text("Ended")));
    for may in [true, false] {
        host.answer("scripts.entries.fire", Ok(Value::Flag(may)));
    }
    run("entry_trigger", &host).expect("it ends with the recording");

    let marks = calls_of(&host, "view.mark");
    assert_eq!(marks, [[time_target(62_000), text("dip to 0.04 A"), text("Flag")]], "the second may not fire");
    assert_eq!(calls_of(&host, "session.notify"), [[text("The current fell to 0.04 A")]]);
    let asked: Vec<Value> = calls_of(&host, "capture.wait_item").into_iter().flatten().collect();
    let after: Vec<Value> = asked.iter().map(|wait| field(wait, "after")).collect();
    let expected = [0, 1_000, 61_000, 62_000, 63_000, 64_000].map(at);
    assert_eq!(after, expected, "each wait goes on where the last one ended");
    assert_eq!(field(&asked[0], "tracks"), Value::List(vec![text("current")]), "the track that still records");
}

/// The field `name` of the map `of`.
#[track_caller]
pub(crate) fn field(of: &Value, name: &str) -> Value {
    let Value::Map(fields) = of else {
        panic!("a map with `{name}`: {of:?}")
    };
    let found = fields.iter().find(|(known, _)| known == name);
    found.unwrap_or_else(|| panic!("no `{name}` in {of:?}")).1.clone()
}

#[test]
fn a_refused_notice_does_not_end_the_trigger() {
    let host = Arc::new(FakeHost::default());
    tracks(&host, &[("current", true)]);
    waits(&host, &[(1_000, "0.2 A"), (2_000, "0.04 A")]);
    host.answer("capture.wait_item", Ok(text("Ended")));
    host.answer("scripts.entries.fire", Ok(Value::Flag(true)));
    host.answer("session.notify", Err(HostError::Failed("one notice a second".to_owned())));
    run("entry_trigger", &host).expect("the marker is there without the notice");
    assert_eq!(calls_of(&host, "view.mark").len(), 1);
}

#[test]
fn a_trigger_without_a_recording_of_its_source_says_so() {
    let host = Arc::new(FakeHost::default());
    tracks(&host, &[("old", false)]);
    let fault = run("entry_trigger", &host).expect_err("nothing records");
    assert!(fault.message.contains("is not recorded"), "{}", fault.message);
}

// ---- for an item that matches ----

/// Has the script started by the entry `entry` for the item at 5 s; two entries of the project wait, each for another one.
fn matched(host: &FakeHost, entry: &str) {
    host.answer("scripts.entries.here", Ok(map([("entry", text(entry)), ("place", map([("Moment", at(5_000))]))])));
    let waits = |entry: &str, settings: &str| map([("entry", text(entry)), ("settings", text(settings))]);
    let entries = vec![
        waits("other", r#"{"track": 3, "filter": "error"}"#),
        waits("plain", ""),
        waits("mine", r#"{"track": 7, "filter": "id == 0x80", "per_minute": 5}"#),
        waits("long", &format!(r#"{{"track": 7, "filter": "text == '{}'"}}"#, "\u{e9}".repeat(200))),
    ];
    host.answer("scripts.entries.list", Ok(map([("entries", Value::List(entries))])));
}

#[test]
fn a_match_is_marked_at_its_item_and_named_after_the_condition() {
    let host = Arc::new(FakeHost::default());
    matched(&host, "mine");
    run("entry_item_mark", &host).expect("it runs");
    assert_eq!(calls_of(&host, "view.mark"), [[time_target(5_000), text("id == 0x80"), text("Flag")]]);
}

#[test]
fn a_long_condition_fits_the_name_of_a_mark() {
    let host = Arc::new(FakeHost::default());
    matched(&host, "long");
    run("entry_item_mark", &host).expect("it runs");
    let marks = calls_of(&host, "view.mark");
    let Value::Text(name) = &marks[0][1] else {
        panic!("a name: {marks:?}")
    };
    assert!(name.starts_with("text == '") && name.len() <= 64, "{name}");
}

#[test]
fn a_match_is_told_with_its_condition_and_a_refused_notice_ends_nothing() {
    for refused in [false, true] {
        let host = Arc::new(FakeHost::default());
        matched(&host, "mine");
        if refused {
            host.answer("session.notify", Err(HostError::Failed("one notice a second".to_owned())));
        }
        run("entry_item_tell", &host).expect("it runs");
        let told = calls_of(&host, "session.notify");
        let Value::Text(told) = &told[0][0] else {
            panic!("a text: {told:?}")
        };
        assert!(told.starts_with("An item matches id == 0x80, at 5"), "{told}");
    }
}

#[test]
fn a_match_stops_the_recording_unless_it_is_over() {
    for (state, stops) in [(map([("Recording", Value::Unit)]), 1), (text("Idle"), 0)] {
        let host = Arc::new(FakeHost::default());
        matched(&host, "mine");
        host.answer("capture.state", Ok(state));
        run("entry_item_stop", &host).expect("it runs");
        assert_eq!(calls_of(&host, "capture.stop").len(), stops);
    }
}

#[test]
fn what_waits_for_an_item_needs_its_place() {
    for name in ["entry_item_mark", "entry_item_tell", "entry_item_stop"] {
        let fault = run(name, &Arc::new(FakeHost::default())).expect_err("it was started by hand");
        assert!(fault.message.contains("put this script on the timeline"), "{}", fault.message);
    }
}
