//! How each kind of chart looks in its tile.

use crate::bench::{Bench, settle};
use eventfull_core::ItemRef;
use eventfull_view::Selection;
use sw_chart_tracks::{ChartKind, Spec};
use sw_chart_ui::ChartWidget;

#[test]
fn a_ladder_with_a_selected_item() {
    let bench = Bench::i2c();
    let mut h = bench.window(ChartWidget::of(&Spec::new(ChartKind::MessageLadder, bench.track())));
    let item = ItemRef { run: bench.track().run, track: bench.track().track, ordinal: 4 };
    bench.context(&h).update(|shared| shared.selection = Selection::item(item)).expect("selected");
    settle(&mut h);
    h.snapshot_options("chart_ladder", &sw_ui_testkit::snapshot_options());
}

#[test]
fn the_load_of_a_bus() {
    let bench = Bench::can();
    let h = &mut bench.window(ChartWidget::of(&Spec::new(ChartKind::BusLoad, bench.track())));
    h.snapshot_options("chart_bus_load", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_chart_its_lane_lacks() {
    let bench = Bench::can();
    let h = &mut bench.window(ChartWidget::of(&Spec::new(ChartKind::AnswerTimes, bench.track())));
    h.snapshot_options("chart_lacks", &sw_ui_testkit::snapshot_options());
}
