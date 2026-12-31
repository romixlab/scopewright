//! What a program logs, as the timeline shows it.

use crate::{LIMIT, Place, lines, numbers, shown, text};
use core::num::NonZeroU16;
use std::time::{SystemTime, UNIX_EPOCH};
use sw_api_types::WallTime;
use sw_capture_api::TrackKind;
use sw_own_tracks::{LINES, LogError, Mode, OwnTracks, Samples, Unit, Value};
use ww_quantity::parse_quantity;
use ww_si::Hertz;
use ww_si::Nanos;

fn quantity(text: &str) -> Value {
    Value::Quantity(Box::new(parse_quantity(text, None).expect("a quantity")))
}

/// `count` samples that rise by 1 mV, at 1 kHz.
fn ramp(count: u32) -> Samples {
    Samples {
        values: (0..count).map(f64::from).collect(),
        unit: Unit::read("mV").expect("a unit"),
        rate: Hertz::base(1_000.0),
        channels: NonZeroU16::MIN,
    }
}

#[test]
fn numbers_texts_and_lines_are_tracks_under_their_names() {
    let place = Place::new();
    let app = place.app();
    let bench = place.program(Mode::Live);
    bench.log("setpoint", quantity("3300 mV"), None).expect("taken");
    bench.log("setpoint", quantity("5 V"), None).expect("taken");
    bench.log("error", Value::Number(0.25), None).expect("taken");
    bench.log("state", text("ramping"), None).expect("taken");
    bench.line(None, "the load is on".to_owned(), None).expect("taken");
    assert!(bench.flush(LIMIT), "all of it is on the timeline: {:?}", bench.trouble());

    let setpoint = shown(&app, "setpoint");
    assert_eq!((setpoint.kind, setpoint.unit.as_str()), (TrackKind::State, "V"));
    assert_eq!(numbers(&app, "setpoint"), [3.3, 5.0]);
    assert_eq!(numbers(&app, "error"), [0.25]);
    assert_eq!(shown(&app, "state").kind, TrackKind::State);
    assert!(lines(&app, "state")[0].contains("ramping"));
    assert_eq!(shown(&app, LINES).kind, TrackKind::Points);
    assert!(lines(&app, LINES)[0].contains("the load is on"));
    assert_eq!(bench.dropped().get(), 0);
}

#[test]
fn the_program_is_there_under_its_name_and_leaves_when_it_closes() {
    let place = Place::new();
    let app = place.app();
    let bench = place.program(Mode::Live);
    assert!(app.actors().iter().any(|name| name.starts_with("supply test")), "{:?}", app.actors());
    bench.log("x", Value::Number(1.0), None).expect("taken");
    assert!(bench.close(LIMIT));
    assert_eq!(bench.log("x", Value::Number(2.0), None), Err(LogError::Closed));
    crate::until("the program leaves", || app.actors().len() == 1);
    assert_eq!(numbers(&app, "x"), [1.0], "what it logged stays");
}

#[test]
fn a_value_lies_between_the_times_before_and_after_its_call() {
    let place = Place::new();
    let app = place.app();
    let bench = place.program(Mode::Live);
    let before = app.now();
    bench.log("x", Value::Number(1.0), None).expect("taken");
    let after = app.now();
    assert!(bench.flush(LIMIT));
    let at = shown(&app, "x").numbers[0].0.get();
    // the clocks are matched to half a round trip over the socket; a whole second would be a wrong clock
    let slack = 1_000_000_000;
    assert!(
        (before.raw() - slack..=after.raw() + slack).contains(&at),
        "{at} is not from {before:?} to {after:?}"
    );
}

#[test]
fn values_of_one_call_and_times_given_keep_their_distance() {
    let place = Place::new();
    let app = place.app();
    let bench = place.program(Mode::Live);
    let since = SystemTime::now().duration_since(UNIX_EPOCH).expect("after 1970");
    let start = i64::try_from(since.as_nanos()).expect("before 2262");
    for (nth, number) in [(0, 1.0), (1, 2.0)] {
        let at = WallTime::new(Nanos::new(start + nth * 1_500_000));
        let group = vec![("pid.p", Value::Number(number)), ("pid.i", Value::Number(-number))];
        bench.log_all(group, Some(at)).expect("taken");
    }
    assert!(bench.flush(LIMIT));
    let (p, i) = (shown(&app, "pid.p").numbers, shown(&app, "pid.i").numbers);
    assert_eq!(p[1].0.get() - p[0].0.get(), 1_500_000);
    assert_eq!((p[0].0, p[1].0), (i[0].0, i[1].0), "both lie at the same times");
}

#[test]
fn a_long_array_is_one_series_without_a_gap() {
    let place = Place::new();
    let app = place.app();
    let bench = place.program(Mode::Live);
    bench.log_samples("wave", ramp(40_000), None).expect("taken");
    bench.log_samples("wave", ramp(10), None).expect("taken");
    assert!(bench.flush(LIMIT), "{:?}", bench.trouble());
    let wave = shown(&app, "wave");
    assert_eq!(
        (wave.kind, wave.unit.as_str(), wave.numbers.len()),
        (TrackKind::Series, "V", 40_010),
        "the app tells a unit without its prefix"
    );
    let length = wave.numbers[40_009].0.get() - wave.numbers[0].0.get();
    assert_eq!(length, 40_009 * 1_000_000, "one sample each millisecond");
}

#[test]
fn a_value_that_does_not_fit_is_refused_and_the_others_go_on() {
    let place = Place::new();
    let app = place.app();
    let bench = place.program(Mode::Live);
    bench.log("rail", quantity("1 V"), None).expect("taken");
    let refused = bench.log("rail", quantity("1 A"), None).expect_err("amperes are no volts");
    assert_eq!(refused.to_string(), "\"rail\" holds V, as its first value did; A does not convert");
    assert_eq!(bench.log_samples("rail", ramp(2), None), Err(LogError::Kind("rail".to_owned())));
    bench.log("rail", quantity("2 V"), None).expect("taken");
    assert!(bench.flush(LIMIT));
    assert_eq!(numbers(&app, "rail"), [1.0, 2.0]);
}

#[test]
fn threads_share_the_tracks() {
    let place = Place::new();
    let app = place.app();
    let bench: OwnTracks = place.program(Mode::Record { wait: LIMIT });
    std::thread::scope(|scope| {
        for name in ["a", "b", "c"] {
            let bench = &bench;
            scope.spawn(move || {
                for number in 0..500 {
                    bench.log(name, Value::Number(f64::from(number)), None).expect("taken");
                    bench.log("all", Value::Number(f64::from(number)), None).expect("taken");
                }
            });
        }
    });
    assert!(bench.flush(LIMIT), "{:?}", bench.trouble());
    for name in ["a", "b", "c"] {
        assert_eq!(numbers(&app, name), (0..500).map(f64::from).collect::<Vec<_>>());
    }
    assert_eq!(numbers(&app, "all").len(), 1_500);
}
