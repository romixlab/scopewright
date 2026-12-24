//! An analysis over a series: it reads whole spans and makes tracks.

use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_script::{FakeSamples, Fault, FaultKind, Go, Language, Limits, MadeData, MadeTrack, Samples, Steps, Value};
use sw_script_rhai::Rhai;
use ww_si::{Count, Nanos};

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
    let MadeData::Series { unit, points } = &mean.data else {
        panic!("a series: {mean:?}")
    };
    assert_eq!(unit, "V");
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

/// Limits with 10 MB for all a script holds.
fn small() -> Limits {
    Limits { memory_max: Count::new(10_000_000), ..Limits::default() }
}

/// What an analysis with `body` over `input` makes within [small].
fn within_small(body: &str, input: &Arc<dyn Samples>) -> Result<Vec<MadeTrack>, Fault> {
    let text = format!("fn analyse(input, settings) {{ {body} }}");
    Rhai.analyse(&text, input, &Value::Unit, &small(), Arc::new(|| Go::On))
}

/// Statements that hold `count` lists of 90,000 numbers, about 2.9 MB each.
fn lists(count: usize) -> String {
    (0..count).map(|nth| format!("let v{nth} = []; v{nth}.pad(90_000, 1); ")).collect()
}

/// `fault` is the memory limit, and says so.
#[track_caller]
fn is_memory(fault: &Fault) {
    assert_eq!(fault.kind, FaultKind::Limit, "{fault:?}");
    assert!(fault.message.contains("together"), "it is the memory: {fault:?}");
}

#[test]
fn the_variables_of_an_analysis_end_at_the_memory_of_all() {
    within_small(&lists(2), &rail()).expect("two lists fit");
    is_memory(&within_small(&format!("{} v0.len();", lists(20)), &rail()).expect_err("twenty do not"));
}

#[test]
fn the_variables_of_the_settings_end_at_the_memory_of_all() {
    // texts, as a look at the values of a list costs steps
    let texts: String = (0..12).map(|nth| format!("let v{nth} = \"\"; v{nth}.pad(60_000, 'x'); ")).collect();
    let text = format!("fn settings() {{ {texts} v0.len(); #{{}} }}");
    let limits = Limits { memory_max: Count::new(500_000), ..Limits::default() };
    is_memory(&Rhai.settings(&text, &limits, Arc::new(|| Go::On)).expect_err("they do not fit"));
}

#[test]
fn the_items_an_analysis_makes_end_at_its_memory() {
    let body = r#"
        let t = track("t");
        for i in 0..100_000 { try { t.item(input.start, input.end, "x", #{ a: "text", b: i, c: i }); } catch { } }
    "#;
    is_memory(&within_small(body, &rail()).expect_err("they do not fit, and the script cannot catch it"));
}

#[test]
fn what_an_analysis_makes_counts_with_its_variables() {
    let values = r#"let t = track("t", "V"); for i in 0..150_000 { t.put(input.start, i); }"#;
    within_small(values, &rail()).expect("the values alone fit");
    is_memory(&within_small(&format!("{} {values}", lists(2)), &rail()).expect_err("not beside two lists"));
}

#[test]
fn an_error_of_an_analysis_is_at_its_place_in_the_text() {
    let place = |body: &str| within_small(body, &rail()).expect_err("it throws").at.expect("it has a place");
    assert_eq!(place("loop { throw 1; }"), place("     { throw 1; }"), "the memory watch moves no place");
}

#[test]
fn more_crossings_than_one_value_holds_are_refused() {
    let square = |count: i64| -> Arc<dyn Samples> {
        let samples = (0..count).map(|ms| (at(ms), if ms % 2 == 0 { 0.0 } else { 1.0 })).collect();
        Arc::new(FakeSamples { unit: "V".to_owned(), samples })
    };
    let body = r#"track("n", "").put(input.start, input.edges(input.start, input.end, 0.5).len());"#;
    within_small(body, &square(5_000)).expect("they fit");
    let fault = within_small(body, &square(6_000)).expect_err("they do not");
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
    within_small(&body(64), &rail()).expect("a symbol");
    let fault = within_small(&body(65), &rail()).expect_err("no symbol");
    assert!(fault.message.contains("at most 64 bytes"), "{fault:?}");
}
