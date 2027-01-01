//! An analysis over a series: it reads whole spans and makes tracks.

use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_script::{FakeSamples, Fault, FaultKind, Go, Language, Limits, MadeData, MadeTrack, Samples, Steps, Value};
use sw_script_rhai::Rhai;
use ww_si::Nanos;

/// Session time `ms` after its start.
fn at(ms: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ms * 1_000_000))
}

/// A rail that is on from 100 ms to 200 ms and from 300 ms to 400 ms, a sample each millisecond.
fn rail() -> Arc<dyn Samples> {
    let level = |ms: i64| {
        if (100..200).contains(&ms) || (300..400).contains(&ms) {
            3.3
        } else {
            0.0
        }
    };
    Arc::new(FakeSamples {
        unit: "V".to_owned(),
        samples: (0..500).map(|ms| (at(ms), level(ms))).collect(),
    })
}

fn analyse(text: &str, settings: &Value) -> Vec<MadeTrack> {
    Rhai.analyse(text, &rail(), settings, &Limits::default(), Arc::new(|| Go::On)).expect("it runs")
}

#[test]
fn the_times_a_rail_is_on_become_a_track() {
    let text = r#"
fn analyse(input, settings) {
    let on = track("on");
    let mean = track("mean", input.unit);
    let from = ();
    for edge in input.edges(input.start, input.end, settings.level) {
        if edge.rising {
            from = edge.at;
        } else if from != () {
            on.item(from, edge.at, "on", #{ time: edge.at - from, ok: edge.at - from == q("100 ms") });
            mean.put(from, input.mean(from, edge.at));
        }
    }
}"#;
    let settings = Value::Map(vec![("level".to_owned(), Value::Float(1.65))]);
    let tracks = analyse(text, &settings);
    let [on, mean] = tracks.as_slice() else {
        panic!("two tracks: {tracks:?}")
    };
    let MadeData::Items(items) = &on.data else {
        panic!("items: {on:?}")
    };
    let spans: Vec<_> = items.iter().map(|(span, _)| *span).collect();
    assert_eq!(spans, [(at(100), at(200)), (at(300), at(400))]);
    assert!(items.iter().all(|(_, item)| item.verdict == sw_items::script::Verdict::Ok), "{items:?}");
    let MadeData::Series { unit, points, spread } = &mean.data else {
        panic!("a series: {mean:?}")
    };
    assert_eq!(unit, "V");
    assert_eq!(spread, &[], "a mean the script puts itself has no spread");
    assert!(points.len() == 2 && points.iter().all(|(_, volts)| (volts - 3.3).abs() < 1e-9), "{points:?}");
}

#[test]
fn an_analysis_reaches_no_command() {
    let text = "fn analyse(input, settings) { session.history.undo(); }";
    let ran = Rhai.analyse(text, &rail(), &Value::Unit, &Limits::default(), Arc::new(|| Go::On));
    ran.expect_err("it has no commands");
}

#[test]
fn too_many_tracks_are_refused() {
    let text = "fn analyse(input, settings) { for i in 0..100 { track(`t${i}`); } }";
    let ran = Rhai.analyse(text, &rail(), &Value::Unit, &Limits::default(), Arc::new(|| Go::On));
    let fault = ran.expect_err("it makes too many");
    assert!(fault.message.contains("at most"), "{fault:?}");
}

/// The settings `text` names.
fn settings(text: &str) -> Result<Value, sw_script::Fault> {
    Rhai.settings(text, &Limits::default(), Arc::new(|| Go::On))
}

#[test]
fn the_settings_a_script_names_are_read() {
    let named = settings(r#"fn settings() { #{ level: "1.65 V" } } fn analyse(input, settings) {}"#).expect("it names one");
    assert_eq!(named, Value::Map(vec![("level".to_owned(), Value::Text("1.65 V".to_owned()))]));
    let none = settings("fn analyse(input, settings) {}").expect("it names none");
    assert_eq!(none, Value::Unit, "a script without `settings` has none");
}

#[test]
fn settings_that_are_no_map_or_do_not_end_are_refused() {
    let fault = settings("fn settings() { 3 }").expect_err("no map");
    assert!(fault.message.contains("a map"), "{fault:?}");
    let limits = Limits::default();
    let ran = Rhai.settings("fn settings() { loop {} }", &limits, Arc::new(|| Go::End));
    let fault = ran.expect_err("it is stopped");
    assert_eq!(fault.kind, sw_script::FaultKind::Stopped, "{fault:?}");
}

#[test]
fn settings_reach_neither_the_input_nor_a_track() {
    settings(r#"fn settings() { track("x"); #{} }"#).expect_err("it makes no track");
}

#[test]
fn a_level_is_a_quantity_of_the_inputs_kind() {
    let text = r#"
fn analyse(input, settings) {
    let on = track("on");
    for edge in input.edges(input.start, input.end, q(settings.level)) {
        on.item(edge.at, edge.at, "edge", #{});
    }
}"#;
    let level = |level: &str| Value::Map(vec![("level".to_owned(), Value::Text(level.to_owned()))]);
    let tracks = analyse(text, &level("1650 mV"));
    assert!(matches!(&tracks[0].data, MadeData::Items(items) if items.len() == 4), "{tracks:?}");
    let ran = Rhai.analyse(text, &rail(), &level("2 A"), &Limits::default(), Arc::new(|| Go::On));
    let fault = ran.expect_err("a current is no level of a voltage");
    assert!(fault.message.contains("`V`"), "{fault:?}");
    assert_eq!(fault.at.map(|at| at.line), Some(4), "it names the line");
}

#[test]
fn a_hundred_spans_of_an_hour_take_a_hundred_questions() {
    let text = r#"
fn analyse(input, settings) {
    let mean = track("mean", input.unit);
    let step = (input.end - input.start) / 100;
    for i in 0..100 {
        let from = input.start + step * i;
        mean.put(from, input.mean(from, from + step));
    }
}"#;
    let tracks = analyse(text, &Value::Unit);
    assert!(matches!(&tracks[0].data, MadeData::Series { points, .. } if points.len() == 100), "{tracks:?}");
}

#[test]
fn an_average_keeps_the_spread_of_its_samples() {
    let text = r#"
fn analyse(input, settings) {
    let mean = track("mean", input.unit);
    mean.average(input, input.start + q("100 ms"), input.start + q("300 ms"));
    mean.average(input, input.start, input.start + q("1 ms"));
}"#;
    let tracks = analyse(text, &Value::Unit);
    let MadeData::Series { points, spread, .. } = &tracks[0].data else {
        panic!("a series: {tracks:?}")
    };
    assert_eq!(points.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [at(0), at(100)], "in time order");
    let [spread] = spread.as_slice() else {
        panic!("one sample alone has no spread: {spread:?}")
    };
    // half of 200 samples at 3.3 V, half at 0 V
    let expected = 1.65 * (200.0_f64 / 199.0).sqrt();
    assert_eq!((spread.at, spread.mean), points[1], "of the second");
    assert!((spread.deviation - expected).abs() < 1e-9, "{spread:?}");
}

#[test]
fn an_average_on_a_track_of_another_kind_or_an_empty_span_is_refused() {
    let refused = |text: &str| made_of(text, &rail()).expect_err("refused").message;
    let why = refused("track(\"m\", \"A\").average(input, input.start, input.end);");
    assert!(why.contains("another unit"), "{why}");
    let why = refused("track(\"m\").average(input, input.start, input.end);");
    assert!(why.contains("holds items"), "{why}");
    let why = refused("track(\"m\", \"V\").average(input, input.start, input.start);");
    assert!(why.contains("no sample"), "{why}");
}

/// What an analysis with `body` over `input` makes.
fn made_of(body: &str, input: &Arc<dyn Samples>) -> Result<Vec<MadeTrack>, Fault> {
    let text = format!("fn analyse(input, settings) {{ {body} }}");
    Rhai.analyse(&text, input, &Value::Unit, &Limits::default(), Arc::new(|| Go::On))
}

#[test]
fn more_crossings_than_one_value_holds_are_refused() {
    let square = |count: i64| -> Arc<dyn Samples> {
        let samples = (0..count).map(|ms| (at(ms), if ms % 2 == 0 { 0.0 } else { 1.0 })).collect();
        Arc::new(FakeSamples { unit: "V".to_owned(), samples })
    };
    let body = r#"track("n", "").put(input.start, input.edges(input.start, input.end, 0.5).len());"#;
    made_of(body, &square(5_000)).expect("they fit");
    let fault = made_of(body, &square(6_000)).expect_err("they do not");
    assert!(fault.message.contains("crossings"), "it says what to do: {fault:?}");
}

#[test]
fn what_the_input_reads_counts_as_steps_and_the_script_cannot_catch_the_end() {
    let limits = Limits { steps_max: Steps::new(1_000_000), ..Limits::default() };
    for read in ["input.edges(input.start, input.end, 1.0)", "input.mean(input.start, input.end)"] {
        // 10,000 rounds are far below the limit by themselves, and read 5,000,000 samples
        let text = format!("fn analyse(input, settings) {{ for i in 0..10_000 {{ try {{ {read}; }} catch {{ }} }} }}");
        let ran = Rhai.analyse(&text, &rail(), &Value::Unit, &limits, Arc::new(|| Go::On));
        assert_eq!(ran.expect_err("it reads too much").kind, FaultKind::Limit, "{read}");
    }
}

#[test]
fn settings_end_after_a_few_steps_as_no_one_can_stop_them() {
    let fault = settings("fn settings() { for i in 0..10_000 { } #{} }").expect_err("too many steps");
    assert_eq!(fault.kind, FaultKind::Limit, "{fault:?}");
}

#[test]
fn settings_hold_small_values_beside_a_large_table_of_the_analysis() {
    let table = "1, ".repeat(2_000);
    settings(&format!("fn settings() {{ #{{}} }} fn analyse(input, settings) {{ let table = [{table}]; }}")).expect("not run");
    settings("fn settings() { let list = []; list.pad(1_000, 1); #{} }").expect("it fits");
    settings("fn settings() { let list = []; list.pad(1_001, 1); #{} }").expect_err("one step could take long");
}

#[test]
fn a_unit_longer_than_a_symbol_is_refused() {
    let body = |bytes: usize| format!(r#"track("a", "{}");"#, "V".repeat(bytes));
    made_of(&body(64), &rail()).expect("a symbol");
    let fault = made_of(&body(65), &rail()).expect_err("no symbol");
    assert!(fault.message.contains("at most 64 bytes"), "{fault:?}");
}

#[test]
fn a_name_stands_for_one_track_of_one_unit() {
    let analyse = |body: &str| {
        let samples: Arc<dyn Samples> = Arc::new(FakeSamples { unit: "V".to_owned(), samples: Vec::new() });
        let text = format!("fn analyse(input, settings) {{ {body} }}");
        Rhai.analyse(&text, &samples, &Value::Unit, &Limits::default(), Arc::new(|| Go::On))
    };
    let tracks = analyse(r#"track("a", "V"); track("a", "V"); track("b"); track("b");"#).expect("each is the same again");
    assert_eq!(tracks.len(), 2);
    for (body, part) in [
        (r#"track("a", "V"); track("a", "A");"#, "holds values in \"V\", not values in \"A\""),
        (r#"track("a", "V"); track("a");"#, "holds values in \"V\", not items"),
        (r#"track("a"); track("a", "V");"#, "holds items, not values in \"V\""),
    ] {
        let fault = analyse(body).expect_err("amperes would be stored as volts");
        assert!(fault.message.contains(part), "{body}: {fault:?}");
    }
}

#[test]
fn settings_have_the_functions_over_bytes() {
    let named = settings(r#"fn settings() { #{ key: hex(from_hex("A55A")) } }"#).expect("as `analyse` has them");
    let Value::Map(fields) = named else { panic!("a map: {named:?}") };
    assert!(
        matches!(&fields[0], (name, Value::Text(key)) if name == "key" && key.eq_ignore_ascii_case("a55a")),
        "{fields:?}"
    );
}
