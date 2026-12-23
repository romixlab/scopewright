//! An analysis over a series: it reads whole spans and makes tracks.

use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_script::{FakeSamples, Go, Language, Limits, MadeData, MadeTrack, Samples, Value};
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
