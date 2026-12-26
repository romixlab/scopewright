//! What a tile shows as it opens, as its recording grows, and as commands set it.

use crate::bench::{Bench, call, settle};
use egui_kittest::kittest::Queryable as _;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_chart_tracks::{ChartKind, Spec};
use sw_chart_ui::{CHART, ChartWidget};
use ve_widget::Widget;

/// `tile` as a layout saves and reads it.
fn saved(tile: &ChartWidget) -> serde_json::Value {
    serde_json::to_value(tile).expect("a tile is saved")
}

#[test]
fn a_tile_opened_on_a_track_shows_its_first_chart_and_is_saved_with_it() {
    let bench = Bench::i2c();
    let kind = sw_panels::widget_kind(CHART).expect("the crate submits it");
    let opened = (kind.spawn)(Some(&WidgetSourceOwned::Track(bench.track())));
    let blank = serde_json::to_value(&opened).expect("a tile is saved");
    let mut tile = blank.clone();
    let fields = tile.as_object_mut().expect("an object");
    fields.remove("type");
    let tile: ChartWidget = serde_json::from_value(tile).expect("a tile reads");
    let h = bench.window(tile);
    let tile = &h.state().tile;
    assert_eq!(tile.error(), None);
    assert_eq!(tile.spec(), Some(&Spec::new(ChartKind::MessageLadder, bench.track())));
    assert_eq!(tile.widget_text().text(), "Message ladder");
    let again: ChartWidget = serde_json::from_value(saved(tile)).expect("a tile reads");
    let h = bench.window(again);
    assert_eq!(h.state().tile.figure().expect("a chart").read["messages"], 12);
}

#[test]
fn a_chart_of_a_later_version_is_told_and_kept() {
    let bench = Bench::i2c();
    let mut json = Spec::new(ChartKind::MessageLadder, bench.track()).json();
    json["kind"] = "hologram".into();
    let mut kept = saved(&ChartWidget::default());
    kept["chart"] = json.to_string().into();
    let h = bench.window(serde_json::from_value(kept.clone()).expect("a tile reads"));
    let error = h.state().tile.error().expect("it cannot be read");
    assert!(error.contains("no chart of tracks has this name"), "{error}");
    assert!(h.query_by_label_contains("cannot read").is_some());
    assert_eq!(saved(&h.state().tile)["chart"], kept["chart"]);
}

#[test]
fn a_chart_goes_on_as_its_recording_grows() {
    let mut bench = Bench::i2c();
    let mut h = bench.window(ChartWidget::of(&Spec::new(ChartKind::MessageLadder, bench.track())));
    assert!(h.query_by_label_contains("12 items read · recording").is_some());
    bench.push((12..20).map(|n| call(n, false)));
    // the chart stands a while before it is computed again
    h.run_steps(12);
    settle(&mut h);
    assert_eq!(h.state().tile.figure().expect("a chart").read["messages"], 20);
    assert!(h.query_by_label_contains("20 items read").is_some());
}

#[test]
fn a_command_leaves_a_chart_for_a_new_tile_and_sets_an_open_one() {
    let bench = Bench::can();
    let board = bench.commands.chart_board();
    board.leave(Spec::new(ChartKind::BusLoad, bench.track()));
    let mut blank = saved(&ChartWidget::of(&Spec::new(ChartKind::MessageLadder, bench.track())));
    blank["chart"] = "".into();
    let mut h = bench.window(serde_json::from_value(blank).expect("a tile reads"));
    let [tile] = &board.tiles()[..] else { panic!("one chart is open") };
    let shown = tile.shown();
    assert_eq!(shown.chart.map(|spec| spec.kind), Some(ChartKind::BusLoad));
    assert!(shown.read.expect("values")["taken"].as_f64().is_some_and(|taken| taken > 0.1));

    board.set(tile.number(), Spec::new(ChartKind::AnswerTimes, bench.track())).expect("it is open");
    settle(&mut h);
    let problem = tile.shown().problem.expect("a frame answers nobody");
    assert_eq!(h.state().tile.error(), Some(problem));
    drop(h);
}

#[test]
fn a_tile_without_a_lane_offers_those_that_have_a_chart() {
    let bench = Bench::i2c();
    let mut h = bench.window(ChartWidget::default());
    assert_eq!(h.state().tile.spec(), None);
    let name = bench.commands.captures().lane_name(bench.track().track).expect("a lane");
    h.get_by_label(&name).click();
    settle(&mut h);
    assert_eq!(h.state().tile.figure().expect("a chart").read["messages"], 12);
}
