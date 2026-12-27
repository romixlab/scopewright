//! The examples that check a stretch of a recording (SCR-13): each over samples in memory that pass and that do not.
//!
//! One that passes makes no item. Each item of one that fails is bad and tells `value` and `limit` as text with its unit,
//! which the entry of the check shows.

use std::path::PathBuf;
use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_items::script::{FieldValueOwned, ScriptItemOwned, Verdict};
use sw_script::{FakeSamples, Fault, Go, Language, Limits, MadeData, MadeTrack, Samples, Value};
use sw_script_rhai::Rhai;
use ww_si::Nanos;

/// The examples that check.
const CHECKS: [&str; 4] = ["check_limits", "check_rise", "check_quiet", "check_count"];

/// What a check found bad: its span in milliseconds, its value and its limit.
type Found = ((i64, i64), String, String);

fn example(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../sw_script/examples/{name}.rhai"));
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{} is read: {error}", path.display()))
}

fn at(ms: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ms * 1_000_000))
}

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

/// Runs the example `name` over `samples` in volts, with `settings` in place of its own.
fn ran(name: &str, settings: &[(&str, Value)], samples: Vec<(SessionTime, f64)>) -> Result<Vec<MadeTrack>, Fault> {
    let input: Arc<dyn Samples> = Arc::new(FakeSamples { unit: "V".to_owned(), samples });
    let settings = Value::Map(settings.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect());
    Rhai.analyse(&example(name), &input, &settings, &Limits::default(), Arc::new(|| Go::On))
}

/// One sample each millisecond up to `end`, `value` of its time.
fn each_ms(end: i64, value: impl Fn(i64) -> f64) -> Vec<(SessionTime, f64)> {
    (0..=end).map(|ms| (at(ms), value(ms))).collect()
}

/// The text `name` of `item`.
#[track_caller]
fn told(item: &ScriptItemOwned, name: &str) -> String {
    let field = item.values.iter().find(|field| field.name.as_str() == name);
    match field.map(|field| &field.value) {
        Some(FieldValueOwned::Text(text)) => text.to_string(),
        other => panic!("`{name}` is a text: {other:?}"),
    }
}

/// What the example `name` finds bad in `samples`.
#[track_caller]
fn found(name: &str, settings: &[(&str, Value)], samples: Vec<(SessionTime, f64)>) -> Vec<Found> {
    let tracks = ran(name, settings, samples).unwrap_or_else(|fault| panic!("{name}: {fault:?}"));
    let [MadeTrack { data: MadeData::Items(items), .. }] = tracks.as_slice() else {
        panic!("one track of items: {tracks:?}")
    };
    let bad = |((from, to), item): &((SessionTime, SessionTime), ScriptItemOwned)| {
        assert_eq!(item.verdict, Verdict::Bad, "a check marks what fails alone: {item:?}");
        ((from.raw() / 1_000_000, to.raw() / 1_000_000), told(item, "value"), told(item, "limit"))
    };
    items.iter().map(bad).collect()
}

fn bad(span: (i64, i64), value: &str, limit: &str) -> Found {
    (span, value.to_owned(), limit.to_owned())
}

#[test]
fn a_signal_outside_its_limits_is_marked_where_it_is() {
    let limits = [("low", text("4.75 V")), ("high", text("5250 mV"))];
    let supply = |ms: i64| match ms {
        100..110 => 4.5,
        200..205 => 5.5,
        290.. => 4.25,
        _ => 5.0,
    };
    let expected = [
        bad((100, 110), "4.5 V", "4.75 V"),
        bad((200, 205), "5.5 V", "5.25 V"),
        bad((290, 300), "4.25 V", "4.75 V"),
    ];
    assert_eq!(
        found("check_limits", &limits, each_ms(300, supply)),
        expected,
        "in time order, in the unit of the signal"
    );
}

#[test]
fn a_ramp_fails_from_where_it_crosses_the_limit() {
    let limits = [("low", text("0 V")), ("high", text("2 V"))];
    #[expect(clippy::cast_precision_loss, reason = "a small number")]
    let ramp = |ms: i64| ms as f64 / 32.0;
    let found = found("check_limits", &limits, each_ms(96, ramp));
    // 2 V at 64 ms is at the limit, and the stretch above begins where the signal reached it
    assert_eq!(found, [bad((64, 96), "3 V", "2 V")]);
}

#[test]
fn a_value_at_a_limit_is_within_it() {
    let limits = [("low", text("1 V")), ("high", text("2 V"))];
    let square = |ms: i64| if ms % 20 < 10 { 1.0 } else { 2.0 };
    assert_eq!(found("check_limits", &limits, each_ms(100, square)), []);
}

#[test]
fn a_fast_signal_is_checked_in_shorter_steps() {
    // 5,999 crossings within 30 ms: more than one call gives
    let samples: Vec<_> = (0..6_000_i64)
        .map(|half| (SessionTime::new(Nanos::new(half * 5_000)), if half % 2 == 1 { 3.0 } else { 0.0 }))
        .collect();
    let count = [("level", text("1.5 V")), ("edges", Value::Integer(3_000))];
    assert_eq!(found("check_count", &count, samples.clone()), [], "each edge counts once");
    let limits = [("low", text("-1 V")), ("high", text("2 V"))];
    assert_eq!(found("check_limits", &limits, samples).len(), 3_000, "each stretch above it");
}

#[test]
fn a_rise_in_time_passes_and_a_slow_one_does_not() {
    let settings = [("level", text("3 V")), ("within", text("10 ms"))];
    let rises_at = |rise: i64| each_ms(50, move |ms| if ms < rise { 0.5 } else { 3.25 });
    for rise in [0, 5, 10] {
        assert_eq!(found("check_rise", &settings, rises_at(rise)), [], "there after {rise} ms");
    }
    assert_eq!(
        found("check_rise", &settings, rises_at(11)),
        [bad((0, 10), "0.5 V", "3 V")],
        "the highest value in the time"
    );
}

#[test]
fn a_stretch_shorter_than_the_time_to_rise_is_no_pass() {
    let settings = [("level", text("3 V")), ("within", text("10 ms"))];
    let fault = ran("check_rise", &settings, each_ms(5, |_| 0.0)).expect_err("nobody knows");
    assert!(fault.message.contains("select a longer one"), "{fault:?}");
}

#[test]
fn a_spread_at_or_above_its_limit_is_not_quiet() {
    let settings = [("spread", text("500 mV"))];
    assert_eq!(found("check_quiet", &settings, each_ms(1_000, |ms| if ms % 2 == 0 { 1.0 } else { 1.25 })), []);
    let jumps = |ms: i64| if ms < 700 { 1.0 } else { 1.5 };
    let found = found("check_quiet", &settings, each_ms(1_000, jumps));
    let [((from, to), value, limit)] = found.as_slice() else {
        panic!("one item: {found:?}")
    };
    assert_eq!((value.as_str(), limit.as_str(), *to), ("0.5 V", "0.5 V", 1_000));
    assert!((698..=700).contains(from), "it begins where the signal jumps: {from} ms");
}

#[test]
fn a_wrong_count_of_edges_fails() {
    let pulses = |ms: i64| if ms % 100 >= 50 { 3.3 } else { 0.0 };
    let count = |edges| [("level", text("1.65 V")), ("edges", Value::Integer(edges))];
    let samples = || each_ms(399, pulses);
    assert_eq!(found("check_count", &count(4), samples()), [], "one in each 100 ms");
    let few = [bad((0, 399), "4 edges", "5 edges")];
    assert_eq!(found("check_count", &count(5), samples()), few, "the whole stretch lacks one");
    let many = [bad((250, 399), "4 edges", "2 edges")];
    assert_eq!(found("check_count", &count(2), samples()), many, "from the first one too many");
}

#[test]
fn a_check_without_a_sample_finds_nothing() {
    for name in CHECKS {
        let settings = Rhai
            .settings(&example(name), &Limits::default(), Arc::new(|| Go::On))
            .expect("it names its settings");
        let Value::Map(settings) = settings else {
            panic!("{name}: settings by name")
        };
        assert!(!settings.is_empty(), "{name} takes its limits as settings");
        let settings: Vec<_> = settings.iter().map(|(name, value)| (name.as_str(), value.clone())).collect();
        assert_eq!(found(name, &settings, Vec::new()), [], "{name}");
    }
}
