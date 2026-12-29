//! Charts of a network, whose Touchstone file the person picks.

use crate::bench::{Bench, SIZE, point, settle};
use egui::pos2;
use egui_kittest::kittest::Queryable as _;
use std::path::PathBuf;
use std::sync::Arc;
use sw_chart_tracks::{ChartKind, Circle, NetworkView, Spec};
use sw_chart_ui::{ChartWidget, Picked, Picker};

/// Picks this file.
struct Hand(PathBuf);

impl Picker for Hand {
    fn pick(&self) -> Picked {
        Box::pin(core::future::ready(Ok(Some(self.0.clone()))))
    }
}

/// An antenna that is matched at 2.45 GHz, as the file of an analyzer: 201 frequencies from 2 to 3 GHz.
fn antenna() -> String {
    let row = |n: u32| {
        let frequency = 2.0 + 0.005 * f64::from(n);
        // a series circuit of 45 ohms, about 50
        let (r, x) = (0.9, 24.0 * (frequency / 2.45 - 2.45 / frequency));
        let under = (r + 1.0) * (r + 1.0) + x * x;
        format!("{frequency:.4} {:.6} {:.6}\n", (r * r - 1.0 + x * x) / under, 2.0 * x / under)
    };
    core::iter::once("# GHz S RI R 50\n".to_owned()).chain((0..=200).map(row)).collect()
}

/// The antenna's file in a folder.
fn kept() -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("antenna.s1p");
    std::fs::write(&path, antenna()).expect("written");
    (folder, path)
}

#[test]
fn an_empty_tile_opens_the_file_that_is_picked() {
    let (_folder, path) = kept();
    let bench = Bench::i2c();
    let mut h = bench.window(ChartWidget::default());
    sw_chart_ui::use_picker(&h.ctx, Arc::new(Hand(path.clone())));
    h.get_by_label_contains("Open a Touchstone file").click();
    h.run_steps(4);
    settle(&mut h);
    let tile = &h.state().tile;
    assert_eq!(tile.error(), None);
    assert_eq!(tile.spec(), Some(&Spec::of_file(ChartKind::SParameters, path.to_str().expect("text"))));
    assert_eq!(tile.figure().expect("a chart").read["frequencies"], 201);
    assert!(
        h.query_by_label_contains("antenna.s1p · 1 port · 201 frequencies").is_some(),
        "the tile says what it reads"
    );

    // written again meanwhile
    std::fs::write(&path, "# GHz S RI R 50\n1 0 0.5\n2 0.5 0\n").expect("written");
    h.get_by_label("Read again").click();
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(h.state().tile.figure().expect("a chart").read["frequencies"], 2);
}

#[test]
fn the_s_parameters_of_an_antenna_with_a_frequency_pointed_at() {
    let (_folder, path) = kept();
    let bench = Bench::i2c();
    let mut spec = Spec::of_file(ChartKind::SParameters, path.to_str().expect("text"));
    spec.settings.network.views = vec![NetworkView::Magnitude, NetworkView::Smith];
    spec.settings.network.markers = vec![2.45e9];
    let h = &mut bench.window(ChartWidget::of(&spec));
    point(h, pos2(SIZE.x * 0.4, SIZE.y * 0.3));
    h.snapshot_options("chart_s_parameters", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_smith_chart_with_a_circle() {
    let (_folder, path) = kept();
    let bench = Bench::i2c();
    let mut spec = Spec::of_file(ChartKind::Smith, path.to_str().expect("text"));
    spec.settings.network.circles = vec![Circle::Swr(2.0)];
    spec.settings.network.markers = vec![2.4e9, 2.5e9];
    let h = &mut bench.window(ChartWidget::of(&spec));
    h.snapshot_options("chart_smith", &sw_ui_testkit::snapshot_options());
}
