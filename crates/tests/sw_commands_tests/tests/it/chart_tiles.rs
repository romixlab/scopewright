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

#[tokio::test]
async fn a_chart_of_a_file_opens_where_its_caller_may_read_the_file() {
    let bench = Bench::on_files();
    crate::project::reach(&bench, (false, false));
    bench.commands.set_widget_kinds([CHART_VIEW.to_owned()]);
    let projects = sw_paths::Folders::under(bench.root.path().to_owned()).projects();
    std::fs::create_dir_all(&projects).expect("the projects folder");
    std::fs::write(projects.join("load.s1p"), "# GHz S RI R 50\n1 0 0.5\n").expect("a file");
    let outside = bench.root.path().join("outside.s1p");
    std::fs::write(&outside, "# GHz S RI R 50\n1 0 0.5\n").expect("a file");
    let (cx, board) = (Bench::agent(), bench.commands.chart_board());

    let smith = Spec::of_file(ChartKind::Smith, "load.s1p");
    let opened = bench.served.charts().open(&cx, document(&smith.json()), None).await.expect("it opens");
    assert_eq!(opened.opened.widget.source, None, "it is of no track");
    let (tile, left) = board.open_bare();
    let left = left.expect("its description waits");
    let file = std::path::Path::new(&left.settings.network.file);
    assert!(file.is_absolute() && file.ends_with("load.s1p"), "{file:?}");
    tile.show(Shown { chart: Some(left), read: None, problem: None });
    let told = tiles(&bench, None).await["tiles"][0].clone();
    assert_eq!(told["number"], opened.number);
    // what it is told it can set again
    bench
        .served
        .charts()
        .set(&cx, opened.number, document(&told["chart"]))
        .await
        .expect("its own chart");
    let around = projects.join("..").join("outside.s1p");
    let around = Spec::of_file(ChartKind::Smith, around.to_str().expect("text"));
    let set = bench.served.charts().set(&cx, opened.number, document(&around.json())).await;
    assert!(matches!(refused(set), Some(ChartErrorOwned::NotAChart { .. })), "it leads out of the folder");

    let hidden = Spec::of_file(ChartKind::Smith, outside.to_str().expect("text"));
    match refused(bench.served.charts().open(&cx, document(&hidden.json()), None).await) {
        Some(ChartErrorOwned::NotAChart { field, .. }) => assert_eq!(field.as_str(), "input.touchstone.file"),
        other => panic!("{other:?}"),
    }
    assert_eq!(board.open_bare().1, None, "nothing waits");
    // the person opened it: an agent that may not read the file learns nothing of it
    tile.show(Shown {
        chart: Some(hidden),
        read: Some(json!({ "ports": 1 })),
        problem: None,
    });
    assert_eq!(tiles(&bench, None).await, json!({ "tiles": [] }));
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

/// A chart of a table opens in the tile of that table (DATA-21).
#[tokio::test(start_paused = true)]
async fn a_chart_of_a_table_opens_above_its_rows_is_told_and_set() {
    let bench = Bench::on_files();
    bench.commands.set_widget_kinds(["data-entry".to_owned()]);
    for path in ["data/bench/iv", "data/bench/cold"] {
        crate::charts::make_table(&bench, path).await;
    }
    let (cx, board) = (Bench::agent(), bench.commands.table_board());
    let project = bench.commands.captures().store().project().id();
    let of = |table: &str, y: Value| json!({ "chart": 1, "kind": "fit", "data": { "table": table }, "input": { "x": "I", "y": y } });
    let cold = json!({ "column": "U", "table": "data/bench/cold" });

    let chart = of("data/bench/iv", json!("U"));
    let opened = bench.served.charts().open(&cx, document(&chart), None).await.expect("it opens");
    assert_eq!(opened.opened.widget.kind.as_str(), "data-entry");
    match &opened.opened.widget.source {
        Some(WidgetSourceOwned::Data(data)) => assert_eq!(data.path.0.as_str(), "data/bench/iv"),
        other => panic!("{other:?}"),
    }
    // what the window does as it draws the tile
    let (tile, left) = board.open(Some((project, "data/bench/iv".to_owned())));
    assert_eq!(
        (tile.number().0, left.as_ref().map(|left| left.chart.document())),
        (opened.number, Some(chart.clone()))
    );
    tile.show(Shown { chart: left, read: Some(json!({ "tables": [] })), problem: None });
    let told = json!({ "number": opened.number, "chart": chart, "problem": null });
    assert_eq!(tiles(&bench, None).await, json!({ "tiles": [told] }));
    assert_eq!(tiles(&bench, Some(opened.number)).await["tiles"][0]["read"], json!({ "tables": [] }));

    let both = of("data/bench/iv", cold);
    bench.served.charts().set(&cx, opened.number, document(&both)).await.expect("it is open");
    assert_eq!(tile.take().map(|spec| spec.chart.document()), Some(both), "a column of another table");
    let other = bench.served.charts().set(&cx, opened.number, document(&of("data/bench/cold", json!("U")))).await;
    assert_eq!(field(refused(other)), "data.table", "the tile is of its table");
    drop(tile);
    let closed = bench.served.charts().set(&cx, opened.number, document(&chart)).await;
    assert_eq!(refused(closed), Some(ChartErrorOwned::NotOpen));
}

/// A chart of a network reads a file by `input.touchstone` and a table by `data.table` (TL-375).
#[tokio::test(start_paused = true)]
async fn s_parameters_of_a_table_open_above_its_rows() {
    let bench = Bench::on_files();
    bench.commands.set_widget_kinds(["data-entry".to_owned()]);
    let path = "data/bench/filter";
    let columns = [("f", "MHz"), ("S21", "dB"), ("S21 phase", "\u{b0}")];
    crate::charts::make_table_of(&bench, path, (&columns, &[[100.0, -0.1, -10.0], [200.0, -3.0, -50.0]])).await;
    let of = |degrees: &str| {
        let curve = json!({ "name": "S21", "decibels": "S21", "degrees": degrees });
        json!({ "chart": 1, "kind": "s_parameters", "data": { "table": path }, "input": { "frequency": "f", "curves": [curve] } })
    };
    let refused_at = bench.served.charts().open(&Bench::agent(), document(&of("none")), None).await;
    assert_eq!(field(refused(refused_at)), "input.curves[0].degrees");
    let opened = bench
        .served
        .charts()
        .open(&Bench::agent(), document(&of("S21 phase")), None)
        .await
        .expect("it opens");
    assert_eq!(opened.opened.widget.kind.as_str(), "data-entry");
}

/// The field that a description is refused for.
fn field(error: Option<ChartErrorOwned>) -> String {
    match error {
        Some(ChartErrorOwned::NotAChart { field, .. }) => field.to_string(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_chart_its_table_lacks_is_refused_and_nothing_waits() {
    let bench = Bench::on_files();
    bench.commands.set_widget_kinds(["data-entry".to_owned()]);
    crate::charts::make_table(&bench, "data/bench/iv").await;
    let project = bench.commands.captures().store().project().id();
    let of = |table: Value, y: Value| json!({ "chart": 1, "kind": "fit", "data": { "table": table }, "input": { "x": "I", "y": y } });
    let iv = || json!("data/bench/iv");
    let wrong = [
        (of(iv(), json!("R")), "input.y"),
        (of(iv(), json!({ "column": "U", "table": "data/none" })), "input.y"),
        (of(iv(), json!({ "column": "U", "csv": "iv.csv" })), "input.y"),
        (of(json!("data/none"), json!("U")), "data.table"),
        (of(json!(7), json!("U")), "data.table"),
    ];
    for (chart, at) in wrong {
        let answer = bench.served.charts().open(&Bench::agent(), document(&chart), None).await;
        assert_eq!(field(refused(answer)), at, "{chart}");
    }
    for path in ["data/bench/iv", "data/none"] {
        assert!(bench.commands.table_board().open(Some((project, path.to_owned()))).1.is_none(), "nothing waits");
    }
}
