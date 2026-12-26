//! The saved description of a chart.

use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture::{Tick, TickSpan};
use sw_chart_tracks::{ChartKind, Fields, From, Preset, Spec};

fn track(track: u64) -> TrackRef {
    TrackRef {
        run: RunId { record: [0xA5; 16], nonce: u64::MAX },
        track: TrackId(track),
    }
}

#[test]
fn a_description_reads_as_it_was_written() {
    let mut spec = Spec::new(ChartKind::MessageLadder, track(u64::MAX - 1));
    assert_eq!(Spec::read(&spec.json().to_string()).expect("a description"), spec);
    spec.title = Some("The supply".to_owned());
    spec.settings.limit = Some(0.005);
    spec.settings.keep_pauses = true;
    spec.span = TickSpan::new(Tick(-5), Tick(7));
    spec.linked = false;
    spec.from[0].fields = Fields::Preset(Preset::UsbPd);
    let fields = Fields::Named {
        sender: "from".to_owned(),
        receiver: Some("to".to_owned()),
        name: None,
        id: Some("number".to_owned()),
        asks: vec!["Ask".to_owned()],
        answers: Vec::new(),
    };
    spec.from.push(From { track: track(2), fields });
    assert_eq!(Spec::read(&spec.json().to_string()).expect("a description"), spec);
}

#[test]
fn a_wrong_description_names_the_field() {
    let good = Spec::new(ChartKind::BusLoad, track(1)).json();
    let with = |at: &str, value: serde_json::Value| {
        let mut json = good.clone();
        *json.pointer_mut(at).expect("the field is there") = value;
        Spec::read(&json.to_string()).expect_err("refused").to_string()
    };
    assert!(with("/chart", 2.into()).starts_with("chart: this app reads version 1"));
    assert!(with("/kind", "pie".into()).contains("message_ladder"));
    assert!(with("/tracks/from", serde_json::json!([])).starts_with("tracks.from: 1 to 16"));
    assert!(with("/tracks/from/0/run/record", "zz".into()).starts_with("tracks.from[0].run"));
    assert!(with("/tracks/span", serde_json::json!([5, 5])).starts_with("tracks.span"));
    assert!(with("/linked", 1.into()).starts_with("linked"));
    let mut json = good;
    json["input"] = serde_json::json!({ "limit": 1.0 });
    let refused = Spec::read(&json.to_string()).expect_err("a load has no limit").to_string();
    assert!(refused.starts_with("input.limit: no such field: window"), "{refused}");
    assert!(Spec::read("{").is_err());
}
