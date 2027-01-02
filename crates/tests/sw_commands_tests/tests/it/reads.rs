//! `capture`'s reads: what a recording of the fake Portwright holds, told through the command API.

use crate::Bench;
use crate::record::{of_pw0, record, recorded};
use futures_lite::StreamExt as _;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, RoleOwned, RunId, SessionTime, SourceRefOwned, TapeRun, TimeRange, TrackId, TrackRef};
use sw_capture_api::{
    Capture as _, CaptureError, Detail, FieldOp, FieldTestOwned, ItemFilterOwned, ItemPageOwned, ItemPlace, ItemQueryOwned, KindStatsOwned,
    Measure, MeasurementOwned, TrackFilterOwned, TrackInfoOwned, TrackKind,
};
use sw_fake_device::{PortState, vbus_cycle_args, vbus_cycle_path};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::origins::DeviceMicros;
use ww_si::{Fixed, Index, Millis, Nanos, Timed};

/// Milliseconds of session time.
fn ms(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at * 1_000_000))
}

pub(crate) fn span(start: i64, end: i64) -> TimeRange {
    TimeRange::new(ms(start), ms(end)).expect("start before end")
}

pub(crate) fn everything() -> TrackFilterOwned {
    TrackFilterOwned { tape: None, source: None, name: None }
}

pub(crate) fn unfiltered() -> ItemFilterOwned {
    ItemFilterOwned { types: MaxLen::default(), text: None, field: None }
}

/// The items whose `field` compares with `value` as `op` says.
pub(crate) fn field(field: &str, op: FieldOp, value: &str) -> ItemFilterOwned {
    let test = FieldTestOwned {
        field: MaxLen::new(field.to_owned()).expect("short"),
        op,
        value: MaxLen::new(value.to_owned()).expect("short"),
    };
    ItemFilterOwned { field: Some(test), ..unfiltered() }
}

pub(crate) async fn listed(bench: &Bench, filter: TrackFilterOwned) -> Vec<TrackInfoOwned> {
    let page = bench
        .served
        .capture()
        .tracks(&Bench::agent(), filter, None, 100)
        .await
        .expect("the tracks are listed");
    assert_eq!(page.next, None, "one page holds them all");
    page.tracks.into_inner()
}

/// The track of the stream at `path`.
pub(crate) async fn track(bench: &Bench, path: &str) -> TrackRef {
    let of = |info: &TrackInfoOwned| info.source.as_ref().is_some_and(|source| source.path.as_str() == path);
    listed(bench, everything()).await.into_iter().find(of).expect("the stream has a track").track
}

pub(crate) async fn page(bench: &Bench, query: ItemQueryOwned) -> ItemPageOwned {
    bench.served.capture().items(&Bench::agent(), query).await.expect("the items are read")
}

pub(crate) fn query(track: TrackRef, range: TimeRange) -> ItemQueryOwned {
    ItemQueryOwned {
        track,
        range,
        filter: unfiltered(),
        detail: Detail::Line,
        after: None,
        limit: 200,
    }
}

fn lines(page: &ItemPageOwned) -> Vec<&str> {
    page.items.iter().map(|item| item.line.as_str()).collect()
}

/// A recording of `paths` in which `feed` runs at 1, 2, .. ms, for `items` items in all. It is 10 ms long and stopped.
async fn recording(bench: &Bench, paths: &[&str], items: usize, feed: impl Fn(usize)) -> TapeRun {
    let tape = record(bench, of_pw0(paths)).await.expect("a tape");
    // the streams open before the first item is fed
    recorded(bench, tape, 0).await;
    tokio::task::yield_now().await;
    for nth in 0..items {
        tokio::time::advance(Duration::from_millis(1)).await;
        feed(nth);
        recorded(bench, tape, nth + 1).await;
    }
    tokio::time::advance(Duration::from_millis(10 - items as u64)).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    tape
}

/// A recording of `paths` while the person cycles VBUS.
async fn of_acts(bench: &Bench, paths: &[&str]) -> TapeRun {
    let tape = record(bench, of_pw0(paths)).await.expect("a tape");
    let cx = Bench::person();
    let plug = bench.served.devices(&cx, bench.index).await.expect("pw0 is mounted");
    let args = vbus_cycle_args(Millis::new(500)).expect("the arguments serialize");
    plug.call(&cx, &vbus_cycle_path(), args).await.expect("a person is not held");
    bench.served.capture().stop(&cx, None).await.expect("it records");
    tape
}

const SAID: [&str; 3] = ["boot", "ready", "ready"];

/// A recording of what `console[0]` gets: "boot", "ready" and "ready" at 1, 2 and 3 ms.
pub(crate) async fn of_text(bench: &Bench) -> TrackRef {
    recording(bench, &["console[0].received"], SAID.len(), |nth| bench.device.consoles()[0].receive(SAID[nth])).await;
    track(bench, "console[0].received").await
}

/// A recording of a current of 100 mA from 1 ms, 300 mA from 2 ms, 200 mA from 3 ms.
pub(crate) async fn of_current(bench: &Bench) -> TrackRef {
    let currents = [100, 300, 200];
    recording(bench, &["plug.current"], currents.len(), |nth| {
        bench.device.plug().measure(Fixed::new(currents[nth]))
    })
    .await;
    track(bench, "plug.current").await
}

#[tokio::test(start_paused = true)]
async fn tracks_are_the_streams_and_the_lanes_of_the_acts() {
    let bench = Bench::new();
    let tape = of_acts(&bench, &["plug.current", "plug.port", "console[0].received"]).await;
    let tracks = listed(&bench, everything()).await;
    let seen: Vec<_> = tracks.iter().map(|info| (info.name.as_str(), info.kind, info.source.is_some())).collect();
    let expected = [
        ("plug.current", TrackKind::Series, true),
        ("plug.port", TrackKind::State, true),
        ("console[0].received", TrackKind::Points, true),
        ("Who", TrackKind::Spans, false),
    ];
    assert_eq!(seen, expected, "each stream recorded, then who did what");
    assert!(tracks.iter().all(|info| info.track.run == tape.run), "{tracks:?}");

    let named = MaxLen::new("PLUG".to_owned()).expect("short");
    assert_eq!(listed(&bench, TrackFilterOwned { name: Some(named), ..everything() }).await, tracks[..2]);
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
        path: MaxLen::new("plug.port".to_owned()).expect("short"),
    };
    assert_eq!(listed(&bench, TrackFilterOwned { source: Some(source), ..everything() }).await, tracks[1..2]);

    let capture = bench.served.capture();
    let first = capture.tracks(&Bench::agent(), everything(), None, 3).await.expect("a page");
    assert_eq!((&first.tracks[..], first.next), (&tracks[..3], Some(tracks[2].track)));
    let last = capture.tracks(&Bench::agent(), everything(), first.next, 3).await.expect("the next page");
    assert_eq!((&last.tracks[..], last.next), (&tracks[3..], None));
}

#[tokio::test(start_paused = true)]
async fn items_come_in_pages_and_by_place() {
    let bench = Bench::new();
    let track = of_text(&bench).await;
    let all = page(&bench, query(track, span(0, 10))).await;
    let expected = [
        "Received number=0 text=boot",
        "Received number=1 text=ready",
        "Received number=2 text=ready",
    ];
    assert_eq!(lines(&all), expected);
    assert_eq!((all.in_range.get(), all.next), (3, None));
    assert_eq!(all.items.iter().map(|item| item.at).collect::<Vec<_>>(), [ms(1), ms(2), ms(3)]);
    assert!(all.items.iter().all(|item| item.fields.is_none() && item.end.is_none()), "{all:?}");
    assert!(all.items.iter().all(|item| item.lasting.is_some()), "a stopped recording is final: {all:?}");

    let first = page(&bench, ItemQueryOwned { limit: 2, ..query(track, span(0, 10)) }).await;
    assert_eq!((lines(&first), first.next), (expected[..2].to_vec(), Some(all.items[1].item)));
    let rest = page(&bench, ItemQueryOwned { limit: 2, after: first.next, ..query(track, span(0, 10)) }).await;
    assert_eq!((lines(&rest), rest.next), (expected[2..].to_vec(), None));
    assert_eq!(lines(&page(&bench, query(track, span(1, 3))).await), expected[..2], "a range leaves out its end");

    let detail = bench.served.capture().item(&Bench::agent(), all.items[1].item).await.expect("the item");
    assert_eq!(detail.view.line.as_str(), expected[1]);
    let fields = detail.view.fields.expect("one item has its fields");
    let fields: Vec<_> = fields.iter().map(|field| (field.name.as_str(), field.value.as_str())).collect();
    assert_eq!(fields, [("number", "1"), ("text", "ready")]);
    assert_eq!(detail.payload.len(), detail.payload_size.get() as usize, "a small payload is whole");
}

#[tokio::test(start_paused = true)]
async fn a_filter_tests_text_type_and_fields() {
    let bench = Bench::new();
    let track = of_text(&bench).await;
    let text = ItemFilterOwned {
        text: Some(MaxLen::new("ready".to_owned()).expect("short")),
        ..unfiltered()
    };
    let typed = |name: &str| ItemFilterOwned {
        types: MaxLen::new(vec![MaxLen::new(name.to_owned()).expect("short")]).expect("one"),
        ..unfiltered()
    };
    for (filter, items) in [
        (text, 2),
        (typed("Received"), 3),
        (typed("Sent"), 0),
        (field("text", FieldOp::Eq, "boot"), 1),
        (field("text", FieldOp::Ne, "boot"), 2),
        (field("text", FieldOp::Contains, "oo"), 1),
        (field("number", FieldOp::Gt, "0"), 2),
        (field("number", FieldOp::Lt, "1"), 1),
        (field("length", FieldOp::Ne, "1"), 0),
    ] {
        let found = page(&bench, ItemQueryOwned { filter: filter.clone(), ..query(track, span(0, 10)) }).await;
        assert_eq!((found.items.len(), found.in_range.get()), (items, items as u64), "{filter:?}");
    }
    let filter = field("text", FieldOp::Eq, "ready");
    let first = page(&bench, ItemQueryOwned { filter: filter.clone(), limit: 1, ..query(track, span(0, 10)) }).await;
    assert_eq!(lines(&first), ["Received number=1 text=ready"]);
    let rest = page(&bench, ItemQueryOwned { filter, limit: 1, after: first.next, ..query(track, span(0, 10)) }).await;
    assert_eq!((lines(&rest), rest.in_range.get(), rest.next), (vec!["Received number=2 text=ready"], 2, None));
}

#[tokio::test(start_paused = true)]
async fn a_quantity_compares_by_its_size() {
    let bench = Bench::new();
    let track = of_current(&bench).await;
    let above = ItemQueryOwned {
        filter: field("value", FieldOp::Gt, "0.15 A"),
        ..query(track, span(0, 10))
    };
    assert_eq!(lines(&page(&bench, above).await), ["300 mA", "200 mA"]);
}

async fn measured(bench: &Bench, track: TrackRef, range: TimeRange, measure: Measure) -> MeasurementOwned {
    let measured = bench.served.capture().measure(&Bench::agent(), track, range, measure).await;
    measured.unwrap_or_else(|e| panic!("{measure:?}: {e:?}"))
}

/// A measurement as text, rounded to 9 digits: "0.2 A".
fn text(measured: &MeasurementOwned) -> String {
    let value = &measured.value;
    let number = (value.value.to_f64() * 1e9).round() / 1e9;
    format!("{number} {}{}", value.prefix.symbol(), value.unit)
}

#[tokio::test(start_paused = true)]
async fn a_current_is_measured_over_time() {
    let bench = Bench::new();
    let track = of_current(&bench).await;
    // 100 mA for 1 ms, 300 mA for 1 ms, 200 mA for 2 ms
    for (measure, expected) in [
        (Measure::Min, "100 mA"),
        (Measure::Max, "300 mA"),
        (Measure::Mean, "0.2 A"),
        (Measure::Rms, "0.212132034 A"),
        (Measure::Integral, "0.0008 A·s"),
        (Measure::Count, "3 item"),
        (Measure::Duration, "2000000 ns"),
        (Measure::Rate, "600 item/s"),
    ] {
        let found = measured(&bench, track, span(0, 5), measure).await;
        assert_eq!((text(&found).as_str(), found.samples.get()), (expected, 3), "{measure:?}");
    }
    let mean = measured(&bench, track, span(0, 5), Measure::Mean).await;
    assert_eq!(mean.range, span(1, 5), "before its first value the track has none");
    let held = measured(&bench, track, span(5, 100), Measure::Max).await;
    assert_eq!(
        (text(&held).as_str(), held.samples.get(), held.range),
        ("200 mA", 0, span(5, 10)),
        "to the tape's end"
    );

    let none = bench.served.capture().measure(&Bench::agent(), track, span(0, 1), Measure::Mean).await;
    assert!(matches!(none, Err(CallError::Api(CaptureError::NotMeasurable))), "{none:?}");
}

#[tokio::test(start_paused = true)]
async fn a_summary_tells_what_a_track_holds() {
    let bench = Bench::new();
    let capture = bench.served.capture();
    let cx = Bench::agent();
    let current = of_current(&bench).await;
    let summary = capture.summary(&cx, current, None).await.expect("a summary");
    assert_eq!((summary.items.get(), summary.first, summary.last), (3, Some(ms(1)), Some(ms(3))));
    assert!(matches!(summary.stats, Some(KindStatsOwned::Series { .. })), "{summary:?}");
    let later = capture.summary(&cx, current, Some(span(3, 10))).await.expect("a summary of a range");
    assert_eq!((later.items.get(), later.first), (1, Some(ms(3))));
    let nothing = capture.summary(&cx, current, Some(span(20, 30))).await.expect("a summary of nothing");
    assert_eq!((nothing.items.get(), nothing.first, nothing.last), (0, None, None));

    let text = of_text(&bench).await;
    let summary = capture.summary(&cx, text, None).await.expect("a summary");
    let Some(KindStatsOwned::Points { by_type }) = summary.stats else {
        panic!("{summary:?}")
    };
    let types: Vec<_> = by_type.iter().map(|count| (count.name.as_str(), count.items.get())).collect();
    assert_eq!(types, [("Received", 3)]);
}

#[tokio::test(start_paused = true)]
async fn a_state_holds_until_the_next_one() {
    let bench = Bench::new();
    let states = [
        PortState::Detached,
        PortState::Attached { contract: Fixed::new(9_000) },
        PortState::Detached,
    ];
    recording(&bench, &["plug.port"], states.len(), |nth| bench.device.plug().bring(states[nth])).await;
    let track = track(&bench, "plug.port").await;
    let capture = bench.served.capture();
    let cx = Bench::agent();

    let expected = ["Detached", "Attached contract=9 V", "Detached"];
    assert_eq!(lines(&page(&bench, query(track, span(0, 10))).await), expected);
    for (at, line) in [(0, None), (1, Some(expected[0])), (2, Some(expected[1])), (9, Some(expected[2]))] {
        let found = capture.value_at(&cx, track, ms(at)).await.expect("readable");
        assert_eq!(found.as_ref().map(|item| item.line.as_str()), line, "at {at} ms");
    }
    let summary = capture.summary(&cx, track, None).await.expect("a summary");
    let Some(KindStatsOwned::State { by_value }) = summary.stats else {
        panic!("{summary:?}")
    };
    let held: Vec<_> = by_value.iter().map(|dwell| (dwell.value.as_str(), dwell.total.get())).collect();
    assert_eq!(held, [("Detached", 8_000_000), ("Attached contract=9 V", 1_000_000)], "to the tape's end");
}

#[tokio::test(start_paused = true)]
async fn a_lane_of_acts_is_read_as_any_track() {
    let bench = Bench::new();
    of_acts(&bench, &["console[0].received"]).await;
    let lanes = listed(&bench, everything()).await;
    let lane = lanes.iter().find(|info| info.kind == TrackKind::Spans).expect("the person's lane").track;
    let acts = page(&bench, ItemQueryOwned { detail: Detail::Fields, ..query(lane, span(0, 20)) }).await;
    assert_eq!((lines(&acts), acts.items[0].end.is_some()), (vec!["devices.pw0.plug.vbus_cycle"], true));
    let fields = acts.items[0].fields.as_ref().expect("asked for");
    assert_eq!((fields[0].name.as_str(), fields[0].value.as_str()), ("path", "devices.pw0.plug.vbus_cycle"));
    let summary = bench.served.capture().summary(&Bench::agent(), lane, None).await.expect("a summary");
    assert!(matches!(summary.stats, Some(KindStatsOwned::Spans { .. })), "{summary:?}");
}

#[tokio::test(start_paused = true)]
async fn what_is_not_there_is_named() {
    let bench = Bench::new();
    let known = of_text(&bench).await;
    let capture = bench.served.capture();
    let cx = Bench::agent();
    let place = |track, nth| ItemPlace { track, at: ms(1), nth: Index::new(nth) };
    let no_tape = TrackRef { run: RunId { record: [9; 16], nonce: 0 }, ..known };
    let no_track = TrackRef { track: TrackId(99), ..known };
    for (item, lookup) in [
        (place(no_tape, 0), LookupError::UnknownTape),
        (place(no_track, 0), LookupError::UnknownTrack),
        (place(known, 1), LookupError::UnknownItem),
    ] {
        let refused = capture.item(&cx, item).await;
        let expected = CaptureError::Lookup { lookup };
        assert!(matches!(&refused, Err(CallError::Api(error)) if *error == expected), "{refused:?}");
    }
    let zero = capture.items(&cx, ItemQueryOwned { limit: 0, ..query(known, span(0, 10)) }).await;
    assert!(matches!(zero, Err(CallError::Common(_))), "an empty page is an argument error: {zero:?}");
    let other = ItemQueryOwned { after: Some(place(no_track, 0)), ..query(known, span(0, 10)) };
    let other = capture.items(&cx, other).await;
    assert!(matches!(other, Err(CallError::Common(_))), "a cursor of another track: {other:?}");
}

#[tokio::test(start_paused = true)]
async fn live_tells_growth_at_most_once_per_interval_until_the_stop() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    let track = track(&bench, "console[0].received").await;
    let capture = bench.served.capture();
    let followed = MaxLen::new(vec![track, track]).expect("few");
    let ((), mut ticks) = capture.live(&Bench::agent(), followed, Millis::new(10)).await.expect("served").expect("followed");
    let first = ticks.next().await.expect("the state now").expect("a tick");
    assert_eq!((first.track, first.items.get(), first.last_item), (track, 0, None));

    for said in ["a", "b"] {
        tokio::time::advance(Duration::from_millis(1)).await;
        bench.device.consoles()[0].receive(said);
    }
    recorded(&bench, tape, 2).await;
    // paused time runs on to the end of the interval by itself
    let grown = ticks.next().await.expect("it grew").expect("a tick");
    assert_eq!((grown.items.get(), grown.last), (2, Some(ms(2))), "both items in one tick");
    let next = page(&bench, ItemQueryOwned { after: first.last_item, ..query(track, span(0, 100)) }).await;
    assert_eq!(next.items.last().map(|item| item.item), grown.last_item);

    for every in [0, 9, 60_001] {
        let followed = MaxLen::new(vec![track]).expect("one");
        let refused = capture.live(&Bench::agent(), followed, Millis::new(every)).await;
        assert!(refused.is_err(), "an interval of {every} ms is an argument error");
    }

    capture.stop(&Bench::person(), None).await.expect("it records");
    assert!(ticks.next().await.is_none(), "a stopped recording grows no more");
}

#[tokio::test(start_paused = true)]
async fn a_stamped_value_reads_as_the_value_with_its_stamp_as_a_field() {
    let bench = Bench::new();
    let level = |nth| Timed::new(DeviceMicros::from_raw(7_u32), nth == 0);
    recording(&bench, &["console[0].level"], 2, |nth| bench.device.consoles()[0].change(level(nth))).await;
    let track = track(&bench, "console[0].level").await;
    let found = page(&bench, ItemQueryOwned { detail: Detail::Fields, ..query(track, span(0, 10)) }).await;
    assert_eq!(lines(&found), ["true", "false"]);
    let fields = found.items[0].fields.as_ref().expect("asked for");
    assert_eq!(fields.iter().map(|field| field.name.as_str()).collect::<Vec<_>>(), ["t", "value"]);
}
