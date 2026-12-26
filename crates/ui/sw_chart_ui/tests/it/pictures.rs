//! How each kind of chart looks in its tile.

use crate::bench::{Bench, settle};
use eventfull_core::ItemRef;
use eventfull_view::Selection;
use sw_chart_tracks::{ChartKind, EyeMask, Hexagon, Spec};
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

/// A picture of the chart of `kind` of the data of [Bench::data], called `name`.
fn picture_of_data(kind: ChartKind, name: &str) {
    let bench = Bench::data();
    let mut spec = Spec::new(kind, bench.track());
    spec.settings.timing.bit = Some(1e-6);
    if kind == ChartKind::Eye {
        let hexagon = Hexagon { tips: [0.25, 0.75], flat: [0.4, 0.6], levels: [1.0, 2.3] };
        spec.settings.timing.mask = Some(EyeMask { hexagon: Some(hexagon), limits: Some([-0.5, 3.8]) });
    }
    let h = &mut bench.window(ChartWidget::of(&spec));
    h.snapshot_options(name, &sw_ui_testkit::snapshot_options());
}

#[test]
fn the_edge_timing_of_data() {
    picture_of_data(ChartKind::EdgeTiming, "chart_edge_timing");
}

#[test]
fn an_eye_with_a_hit_of_its_mask() {
    picture_of_data(ChartKind::Eye, "chart_eye");
}

#[test]
fn the_bathtub_of_data() {
    picture_of_data(ChartKind::Bathtub, "chart_bathtub");
}

#[test]
fn a_constellation_of_which_q_is_larger() {
    let bench = Bench::iq();
    let mut spec = Spec::new(ChartKind::Constellation, bench.track());
    // the symbols alone, without the carrier after them
    spec.span = sw_capture::TickSpan::new(sw_capture::Tick(0), sw_capture::Tick(2_900_000));
    let h = &mut bench.window(ChartWidget::of(&spec));
    h.snapshot_options("chart_constellation", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_spectrum_over_its_mask() {
    let bench = Bench::iq();
    let mut spec = Spec::new(ChartKind::SpectralMask, bench.track());
    let radio = &mut spec.settings.radio;
    (radio.quadrature, radio.points) = (Some(1), Some(256));
    radio.mask = vec![[0.0, -15.0], [300_000.0, -15.0], [300_000.0, -20.0], [500_000.0, -20.0]];
    radio.mirrored = true;
    let h = &mut bench.window(ChartWidget::of(&spec));
    h.snapshot_options("chart_spectral_mask", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_waterfall_with_the_spectrum_of_the_row_pointed_at() {
    // the noise tells each row of the steady tone from the next
    let bench = Bench::noisy_iq(1.0);
    let mut spec = Spec::new(ChartKind::Waterfall, bench.track());
    (spec.settings.radio.quadrature, spec.settings.radio.points) = (Some(1), Some(64));
    let h = &mut bench.window(ChartWidget::of(&spec));
    crate::bench::point(h, egui::pos2(crate::bench::SIZE.x * 0.3, crate::bench::SIZE.y * 0.72));
    h.snapshot_options("chart_waterfall", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_chart_its_lane_lacks() {
    let bench = Bench::can();
    let h = &mut bench.window(ChartWidget::of(&Spec::new(ChartKind::AnswerTimes, bench.track())));
    h.snapshot_options("chart_lacks", &sw_ui_testkit::snapshot_options());
}
