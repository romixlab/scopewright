//! Ladders and answer times.

use crate::{Made, led};
use sw_capture::EventsTrack;
use sw_chart_tracks::{ChartKind, Fields, From, NoChart, Progress, Settings, Spec, offers_of};
use sw_items::i2c::{I2C_CALL_PATH, I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use sw_items::pd::{
    PD_MESSAGE_PATH, PdBodyOwned, PdDataRole, PdDirection, PdHeader, PdKind, PdMessageOwned, PdPacket, PdPort, PdPowerRole, PdReceipt,
    PdRevision, PdSender,
};
use ve_chart::Mark;
use ww_api::prelude::{MaxLen, U7};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_i2c::I2cAddress;
use ww_si::Nanos;

fn items_track(item_path: &str) -> EventsTrack<'_> {
    EventsTrack {
        label: "made",
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path,
        item_wire: sw_items::WIRE,
        spans: true,
    }
}

/// A write of `data` to `address` that took `at` microseconds, done or failed.
fn call(at: [i64; 2], (address, data): (u8, &[u8]), outcome: I2cOutcomeOwned) -> ([i64; 2], Vec<u8>) {
    let data = MaxLen::new(data.to_vec()).expect("short enough");
    let call = I2cCallOwned {
        start: Nanos::new(at[0] * 1_000),
        end: Nanos::new(at[1] * 1_000),
        addr: I2cAddress::Seven(U7::new(address).expect("7 bits")),
        parts: MaxLen::new(vec![I2cPartOwned::Write { data }]).expect("one part"),
        outcome,
    };
    (at, call.to_ww_bytes_owned().expect("the call encodes"))
}

fn failed() -> I2cOutcomeOwned {
    I2cOutcomeOwned::Failed {
        error: MaxLen::new("bus stuck".to_owned()).expect("short enough"),
    }
}

#[test]
fn the_ladder_of_a_bus_leads_from_each_arrow_to_its_transaction() {
    let mut made = Made::new(&items_track(I2C_CALL_PATH));
    let calls = [
        call([100, 300], (0x68, &[0x75]), I2cOutcomeOwned::Done),
        call([400, 500], (0x08, &[1, 2]), failed()),
        call([900_000, 900_100], (0x68, &[0x3B]), I2cOutcomeOwned::Done),
    ];
    made.push(calls);
    let figure = made.figure(Spec::new(ChartKind::MessageLadder, made.track())).expect("a ladder");
    assert_eq!(figure.read["partners"], serde_json::json!(["Host", "0x68", "0x08"]));
    assert_eq!(figure.read["went_wrong"], 1);
    let wrong = &figure.read["first_went_wrong"][0];
    assert_eq!((&wrong["name"], &wrong["fault"]), (&"W 01 02".into(), &"failed".into()), "the lane's own words");
    assert_eq!(led(&figure, (0, "messages")), [vec![0], vec![2], vec![1]], "the arrows of a kind stand together");
    assert_eq!(led(&figure, (0, "faults")), [vec![1]]);
    let notes = figure.chart.notes.join("\n");
    assert!(notes.contains("0 s is 100 µs of the session."), "{notes}");
}

#[test]
fn a_selected_item_is_ringed_and_its_ring_means_the_same_mark() {
    let mut made = Made::new(&items_track(I2C_CALL_PATH));
    made.push((0..5).map(|n| call([n * 100, n * 100 + 50], (0x68, &[1]), I2cOutcomeOwned::Done)));
    let figure = made.figure(Spec::new(ChartKind::MessageLadder, made.track())).expect("a ladder");
    let own = figure.chart.panes[0].layers.len();
    let marked = figure.marked(&[made.item(3)]);
    let ring = &marked.chart.panes[0].layers[own];
    assert!(matches!(&ring.mark, Mark::Arrows(arrows) if arrows.len() == 1), "{ring:?}");
    let hit = ve_chart::Hit {
        pane: 0,
        layer: own,
        row: Some(0),
        values: [0.0; 2],
        at: [0.0; 2],
        distance: 0.0,
    };
    let (at, row) = marked.own(&hit);
    assert_eq!(figure.items(at, row.expect("a row")), [made.item(3)]);
    let other = eventfull_core::ItemRef {
        run: sw_api_types::RunId { nonce: 9, ..made.run() },
        ..made.item(3)
    };
    assert_eq!(figure.marked(&[other]).chart.panes[0].layers.len(), own, "an item of another run is none of these");
}

/// A USB PD message a port with `power` sent.
fn supply(at: [i64; 2], power: PdPowerRole, kind: PdKind) -> ([i64; 2], Vec<u8>) {
    let sender = PdSender::Port { power, data: PdDataRole::Host };
    let message = PdMessageOwned {
        start: Nanos::new(at[0] * 1_000),
        end: Nanos::new(at[1] * 1_000),
        port: PdPort::Other,
        direction: PdDirection::Received,
        packet: Some(PdPacket::Sop),
        kind,
        header: Some(PdHeader { revision: PdRevision::R3, number: 0, sender }),
        receipt: PdReceipt::Came { after: Nanos::new(1) },
        body: PdBodyOwned::Nothing,
        bytes: MaxLen::new(Vec::new()).expect("empty"),
    };
    (at, message.to_ww_bytes_owned().expect("the message encodes"))
}

/// A source offers, the sink asks 2 ms later, the source accepts after 5 ms; a second request stays open.
fn negotiation() -> Made {
    let mut made = Made::new(&items_track(PD_MESSAGE_PATH));
    let (source, sink) = (PdPowerRole::Source, PdPowerRole::Sink);
    made.push([
        supply([0, 1_000], source, PdKind::SourceCapabilities),
        supply([3_000, 3_500], sink, PdKind::Request),
        supply([8_500, 9_000], source, PdKind::Accept),
        supply([20_000, 20_500], sink, PdKind::Request),
    ]);
    made
}

#[test]
fn a_power_negotiation_has_answer_times_that_lead_to_question_and_answer() {
    let made = negotiation();
    let mut spec = Spec::new(ChartKind::AnswerTimes, made.track());
    spec.settings.limit = Some(0.004);
    let figure = made.figure(spec).expect("answer times");
    assert_eq!((&figure.read["answers"], &figure.read["without_answer"]), (&2.into(), &1.into()));
    assert_eq!(figure.read["answers_over_limit"], 1);
    let longest = figure.read["longest_s"].as_f64().expect("a number");
    assert!((longest - 0.005).abs() < 1e-9, "{longest}");
    assert_eq!(figure.read["slowest"][0]["name"], "Request");
    assert_eq!(led(&figure, (1, "answers")), [vec![0, 1], vec![1, 2]]);
    let bars: Vec<Vec<u64>> = led(&figure, (0, "answers")).into_iter().filter(|items| !items.is_empty()).collect();
    assert_eq!(bars, [vec![0, 1], vec![1, 2]], "a bar leads to the answers it counts");
}

#[test]
fn a_ladder_of_a_negotiation_says_who_waited() {
    let figure = negotiation();
    let figure = figure.figure(Spec::new(ChartKind::MessageLadder, figure.track())).expect("a ladder");
    assert_eq!(figure.read["partners"], serde_json::json!(["Source", "Sink"]));
    assert_eq!(figure.read["first_answers"][1]["answered"]["name"], "Accept");
    assert_eq!(figure.read["first_without_answer"][0]["ordinal"], 3);
}

#[test]
fn a_span_reads_its_messages_alone() {
    let made = negotiation();
    let mut spec = Spec::new(ChartKind::MessageLadder, made.track());
    let json = serde_json::json!({ "chart": 1, "kind": "message_ladder", "tracks": { "from": spec.json()["tracks"]["from"], "span": [2_000_000, 10_000_000] } });
    spec = Spec::read(&json.to_string()).expect("a chart of a span");
    let figure = made.figure(spec.clone()).expect("a ladder");
    assert_eq!(figure.read["messages"], 2);
    assert_eq!(figure.origin, Some(sw_capture::Tick(2_000_000)), "time counts from the start of the span");
    spec.span = sw_capture::TickSpan::new(sw_capture::Tick(30_000_000), sw_capture::Tick(40_000_000));
    assert!(matches!(made.figure(spec), Err(NoChart::Empty)));
}

#[test]
fn a_chart_goes_on_as_its_run_grows_and_equals_one_read_at_once() {
    let mut made = Made::new(&items_track(I2C_CALL_PATH));
    let spec = Spec::new(ChartKind::MessageLadder, made.track());
    let mut job = made.job(spec.clone()).expect("a job");
    assert!(matches!(job.run(&Progress::default()), Err(NoChart::Empty)), "nothing is recorded yet");
    for part in 0..3 {
        made.push((0..4).map(|n| call([part * 1_000 + n * 100, part * 1_000 + n * 100 + 50], (0x68, &[1]), I2cOutcomeOwned::Done)));
        let progress = Progress::default();
        let grown = job.run(&progress).expect("a ladder");
        assert_eq!(progress.read(), 4, "what was read is not read again");
        let whole = made.figure(spec.clone()).expect("a ladder");
        assert_eq!((&grown.chart, &grown.read, &grown.leads), (&whole.chart, &whole.read, &whole.leads));
    }
    let stopped = Progress::default();
    stopped.stop();
    assert!(matches!(job.run(&stopped), Err(NoChart::Stopped)));
    let mut changed = spec;
    changed.settings = Settings { keep_pauses: true, ..Settings::default() };
    assert!(job.take(&changed), "a setting reads nothing anew");
    changed.span = sw_capture::TickSpan::new(sw_capture::Tick(0), sw_capture::Tick(1));
    assert!(!job.take(&changed), "another span does");
}

#[test]
fn fields_a_person_names_make_a_chart_of_any_events() {
    let made = negotiation();
    let fields = Fields::Named {
        sender: "direction".to_owned(),
        receiver: None,
        name: Some("kind".to_owned()),
        id: None,
        asks: vec!["Request".to_owned()],
        answers: vec!["Accept".to_owned()],
    };
    let mut spec = Spec::new(ChartKind::MessageLadder, made.track());
    spec.from = vec![From { track: made.track(), fields: fields.clone() }];
    let figure = made.figure(spec.clone()).expect("a ladder");
    assert_eq!(figure.read["partners"], serde_json::json!(["Received", "others"]));
    let Fields::Named { sender, .. } = &mut spec.from[0].fields else {
        panic!("named")
    };
    *sender = "nobody".to_owned();
    let refused = made.figure(spec).expect_err("no such field");
    assert!(refused.to_string().contains("nobody"), "{refused}");
}

#[test]
fn a_lane_says_which_charts_it_lacks_and_why() {
    let made = Made::new(&items_track(I2C_CALL_PATH));
    let offers = offers_of(made.captures.store(), made.track());
    let off = |kind| offers.iter().find(|offer| offer.kind == kind).expect("every kind is there").off;
    assert_eq!((off(ChartKind::MessageLadder), off(ChartKind::BusLoad)), (None, None));
    assert!(off(ChartKind::AnswerTimes).is_some_and(|why| why.contains("one item")));

    let other = Made::new(&EventsTrack { spans: false, ..items_track("Act") });
    let offers = offers_of(other.captures.store(), other.track());
    let of_messages = offers.iter().filter(|offer| !offer.kind.is_of_timing());
    assert!(of_messages.clone().all(|offer| offer.off.is_some()), "nobody knows who sends these: {offers:?}");
    let edges = offers.iter().find(|offer| offer.kind == ChartKind::EdgeTiming).expect("every kind is there");
    assert_eq!(edges.off, None, "an instant is an edge, whoever sends it");
}
