//! `charts.open`, `charts.set` and `charts.tiles` through the gate (TL-375): the charts of recorded tracks an agent opens.

use crate::Bench;
use crate::session::refused;
use serde_json::{Value, json};
use sw_api::Scopewright as _;
use sw_api::sw_capture_api::JsonTextOwned;
use sw_api_types::{TrackRef, WidgetSourceOwned};
use sw_capture::{Capture, EventsTrack, TrackHints};
use sw_chart_board::Shown;
use sw_chart_tracks::{CHART_VIEW, ChartKind, Spec};
use sw_charts_api::{ChartErrorOwned, Charts as _};
use ww_api::prelude::MaxLen;

fn document(chart: &Value) -> JsonTextOwned {
    JsonTextOwned { json: MaxLen::new(chart.to_string()).expect("short") }
}

/// A recording of an events track of items `path`, still empty.
fn track(bench: &Bench, path: &str) -> (Capture, TrackRef) {
    bench.commands.set_widget_kinds([CHART_VIEW.to_owned()]);
    let mut capture = bench.commands.captures().begin(1).expect("a run");
    let shape = EventsTrack {
        label: "bus",
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: path,
        item_wire: sw_items::WIRE,
        spans: true,
    };
    let (track, _writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    let track = TrackRef { run: capture.id(), track };
    (capture, track)
}

async fn tiles(bench: &Bench, number: Option<u32>) -> Value {
    let told = bench.served.charts().tiles(&Bench::agent(), number).await.expect("listed");
    serde_json::from_str(&told.json).expect("JSON")
}

#[tokio::test(start_paused = true)]
async fn a_chart_opens_on_its_track_is_told_and_set() {
    let bench = Bench::new();
    let (_capture, track) = track(&bench, sw_items::i2c::I2C_CALL_PATH);
    let (cx, board) = (Bench::agent(), bench.commands.chart_board());
    let ladder = Spec::new(ChartKind::MessageLadder, track);
    let opened = bench.served.charts().open(&cx, document(&ladder.json()), None).await.expect("it opens");
    assert_eq!(opened.opened.widget.kind.as_str(), CHART_VIEW);
    assert_eq!(opened.opened.widget.source, Some(WidgetSourceOwned::Track(track)));

    // what the window does as it draws the tile
    let (tile, left) = board.open(Some(track));
    assert_eq!((tile.number().0, left.as_ref()), (opened.number, Some(&ladder)));
    tile.show(Shown { chart: left, read: Some(json!({ "messages": 0 })), problem: None });
    let chart = json!({ "number": opened.number, "chart": ladder.json(), "problem": null });
    assert_eq!(tiles(&bench, None).await, json!({ "tiles": [chart] }));
    assert_eq!(tiles(&bench, Some(opened.number)).await["tiles"][0]["read"]["messages"], 0);

    let load = Spec::new(ChartKind::BusLoad, track);
    bench.served.charts().set(&cx, opened.number, document(&load.json())).await.expect("it is open");
    assert_eq!(tile.take(), Some(load.clone()));
    drop(tile);
    let closed = bench.served.charts().set(&cx, opened.number, document(&load.json())).await;
    assert_eq!(refused(closed), Some(ChartErrorOwned::NotOpen));
}

#[tokio::test(start_paused = true)]
async fn a_chart_its_track_lacks_is_refused_with_the_reason() {
    let bench = Bench::new();
    let (_capture, track) = track(&bench, "Text");
    let mut chart = Spec::new(ChartKind::MessageLadder, track).json();
    let lacks = |answer| match refused(answer) {
        Some(ChartErrorOwned::NotAChart { field, why }) => (field.to_string(), why.to_string()),
        other => panic!("{other:?}"),
    };
    let cx = Bench::agent();
    let (field, why) = lacks(bench.served.charts().open(&cx, document(&chart), None).await);
    assert_eq!(field, "tracks.from[0]");
    assert!(why.contains("who sends"), "{why}");
    chart["kind"] = "hologram".into();
    assert_eq!(lacks(bench.served.charts().open(&cx, document(&chart), None).await).0, "kind");
    assert_eq!(bench.commands.chart_board().open(Some(track)).1, None, "nothing waits");
}
