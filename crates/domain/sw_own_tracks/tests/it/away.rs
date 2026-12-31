//! An app that is not there, goes away, comes back or is slow.

use crate::{LIMIT, Place, lines, numbers, shown, text, until};
use std::time::Instant;
use sw_client::ConnectError;
use sw_own_tracks::{LINES, LogError, Mode, OpenError, OwnTracks, Value};
use ww_si::{Count, Millis};

/// A limit that passes soon.
const SHORT: Millis<u32> = Millis::new(50);

#[test]
fn without_an_app_the_program_is_told() {
    let place = Place::new();
    let refused = OwnTracks::open(&place.options(), Mode::Live).expect_err("nobody listens");
    assert!(
        matches!(refused, OpenError::Connect(ConnectError::NoWindow(None) | ConnectError::Folder(_))),
        "{refused:?}"
    );
}

#[test]
fn live_values_are_dropped_while_the_app_is_away_and_the_next_app_says_so() {
    let place = Place::new();
    let first = place.app();
    let bench = place.program(Mode::Live);
    bench.log("x", Value::Number(1.0), None).expect("taken");
    assert!(bench.flush(LIMIT));
    first.close();
    until("the program sees that the app is gone", || !bench.is_connected());
    for number in [2.0, 3.0] {
        bench.log("x", Value::Number(number), None).expect("a live call never fails for an app");
    }
    assert_eq!(bench.dropped().get(), 2);

    let second = place.app();
    until("the program is back", || bench.is_connected());
    bench.log("x", Value::Number(4.0), None).expect("taken");
    assert!(bench.flush(LIMIT), "{:?}", bench.trouble());
    let told = lines(&second, "x");
    assert!(told[0].contains("2 values dropped"), "{told:?}");
    assert_eq!(shown(&second, "x").items.len(), 2, "the note and the value after it: {told:?}");
    let gap = lines(&second, LINES);
    assert!(gap[0].contains("connected again"), "{gap:?}");
    assert_eq!(bench.dropped().get(), 2);
}

#[test]
fn a_recording_call_waits_for_the_app_and_loses_nothing() {
    let place = Place::new();
    let first = place.app();
    let bench = place.program(Mode::Record { wait: LIMIT });
    bench.log("x", Value::Number(1.0), None).expect("taken");
    assert!(bench.flush(LIMIT));
    first.close();
    until("the program sees that the app is gone", || !bench.is_connected());
    let second = std::thread::scope(|scope| {
        let waits = scope.spawn(|| bench.log("x", Value::Number(2.0), None));
        let second = place.app();
        waits.join().expect("no panic").expect("it waited for the app");
        second
    });
    assert!(bench.flush(LIMIT), "{:?}", bench.trouble());
    assert_eq!(numbers(&second, "x"), [2.0]);
    assert_eq!(bench.dropped().get(), 0);
}

#[test]
fn a_recording_call_fails_at_its_limit() {
    let place = Place::new();
    let app = place.app();
    let bench = place.program(Mode::Record { wait: SHORT });
    app.close();
    until("the program sees that the app is gone", || !bench.is_connected());
    assert_eq!(bench.log("x", Value::Number(1.0), None), Err(LogError::Waited(SHORT)));
}

/// The person is asked before the tracks are made and does not answer: the app takes nothing.
#[test]
fn a_slow_app_costs_a_live_program_values_but_no_time() {
    let place = Place::new();
    let app = place.app();
    app.ask_for_edits().expect("a policy");
    let bench = OwnTracks::with_queue(&place.options(), Mode::Live, Count::new(10)).expect("the app is there");
    for number in 0..100 {
        bench.log("x", Value::Number(f64::from(number)), None).expect("a live call never fails for an app");
    }
    // up to ten are on their way, ten more wait
    assert!(bench.dropped().get() >= 80, "{} dropped", bench.dropped().get());
    assert!(bench.trouble().is_some_and(|why| why.contains("slower")), "it says why");
    assert!(!bench.close(SHORT), "the app takes nothing");
    assert_eq!(bench.dropped().get(), 100, "what waited is counted too");
}

#[test]
fn a_slow_app_makes_a_recording_call_fail_at_its_limit() {
    let place = Place::new();
    let app = place.app();
    app.ask_for_edits().expect("a policy");
    let mode = Mode::Record { wait: SHORT };
    let bench = OwnTracks::with_queue(&place.options(), mode, Count::new(1)).expect("the app is there");
    let refused = (0..3).find_map(|_| bench.log("state", text("ramping"), None).err());
    assert_eq!(refused, Some(LogError::Waited(SHORT)));
}

#[test]
fn the_end_takes_no_longer_than_its_limit() {
    let place = Place::new();
    let app = place.app();
    let bench = place.program(Mode::Record { wait: LIMIT });
    bench.log("x", Value::Number(1.0), None).expect("taken");
    app.ask_for_edits().expect("a policy");
    app.close();
    until("the program sees that the app is gone", || !bench.is_connected());
    let start = Instant::now();
    bench.close(SHORT);
    assert!(start.elapsed() < crate::WAIT_MAX, "it ends without the app");
    assert_eq!(bench.log("x", Value::Number(2.0), None), Err(LogError::Closed));
}
