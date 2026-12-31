//! What the tests of the tiles share: the sweep of `eventfull_dataset` open in a tile, in a window that waits for its
//! reads.

use egui::{Color32, Pos2, Rect, Shape, Ui, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_dataset::{MemoryTable, TableSource};
use std::sync::Arc;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_commands::SettledTasks;
use sw_data_ui::{OpenTable, Reader};
use sw_panels::puck::{Puck, give};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ww_api::prelude::MaxLen;

/// The path `path` of the project.
pub(crate) fn at(path: &str) -> DataRefOwned {
    let path = DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path"));
    DataRefOwned { place: DataPlaceOwned::Project, path }
}

/// `source` open as `data/<name>`.
pub(crate) fn table(name: &str, source: impl TableSource + 'static) -> OpenTable {
    OpenTable::new(at(&format!("data/{name}")), Arc::new(source))
}

/// The sweep of 401 rows: `frequency`, `gain`, `phase`, `coherence`, three cells missing.
pub(crate) fn sweep() -> OpenTable {
    table("sweep", MemoryTable::sweep())
}

/// A window of 900 by 600 points that shows with `ui` what `make` makes over a [Reader]. A read that a frame starts has
/// ended by the next frame.
pub(crate) fn shown<S: 'static>(make: impl FnOnce(Reader) -> S, ui: impl FnMut(&mut S, &mut Ui) + 'static) -> Harness<'static, S> {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let tasks = Arc::new(SettledTasks::new());
    let state = make(Reader::new(runtime, tasks.clone()));
    let mut h = sw_ui_testkit::settled_with(vec2(900.0, 600.0), (manual, tasks), ui, state);
    h.run_steps(4);
    h
}

/// Three frames with `puck` given before each, and those that its reads take.
pub(crate) fn push<S>(h: &mut Harness<'_, S>, puck: Puck) {
    for _ in 0..3 {
        give(&h.ctx, puck);
        h.step();
    }
    h.run_steps(4);
}

/// Where the marks of the plot of `name` lie: between its axes.
pub(crate) fn area<S>(h: &Harness<'_, S>, name: &str) -> Rect {
    let plot = h.get_by_label(&format!("Plot of {name}")).rect();
    areas(h).into_iter().find(|area| plot.contains_rect(*area)).expect("a plot has its axes")
}

/// Where the marks of each plot lie.
pub(crate) fn areas<S>(h: &Harness<'_, S>) -> Vec<Rect> {
    let of = |axis| h.query_all_by_label(axis).map(|strip| strip.rect()).collect::<Vec<_>>();
    let sides = of("Left axis").into_iter().zip(of("Right axis"));
    sides.map(|(left, right)| Rect::from_min_max(left.right_top(), right.left_bottom())).collect()
}

/// Every shape of the last frame, those in groups one by one.
pub(crate) fn shapes<S>(h: &Harness<'_, S>) -> Vec<Shape> {
    fn flat(shape: &Shape, all: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| flat(shape, all)),
            Shape::Noop => {}
            shape => all.push(shape.clone()),
        }
    }
    let mut all = Vec::new();
    h.output().shapes.iter().for_each(|clipped| flat(&clipped.shape, &mut all));
    all
}

/// The corners of what a chart draws in `ink` within `area`.
pub(crate) fn inked<S>(h: &Harness<'_, S>, area: Rect, ink: Color32) -> Vec<Pos2> {
    let mut corners = Vec::new();
    for shape in shapes(h) {
        if let Shape::Mesh(mesh) = shape {
            let here = mesh.vertices.iter().filter(|corner| corner.color == ink && area.expand(1.0).contains(corner.pos));
            corners.extend(here.map(|corner| corner.pos));
        }
    }
    corners
}

/// The colours of a chart in the theme of the window.
pub(crate) fn palette<S>(h: &Harness<'_, S>) -> ve_chart::Palette {
    ve_chart_ui::palette(&ve_theme::Tokens::of(&h.ctx, h.ctx.theme()))
}

/// A colour of a chart as egui has it.
pub(crate) fn ink([red, green, blue]: ve_chart::Rgb) -> Color32 {
    Color32::from_rgb(red, green, blue)
}

/// A read through [Reading](sw_data_ui::Reading) is shown in the frame after the one that asked for it.
#[test]
fn a_tile_shows_what_it_read() {
    let mut h = shown(
        |reader| (sweep(), sw_data_ui::Reading::new(reader), None::<String>),
        |(table, reading, text), ui| {
            if text.is_none() && !reading.is_reading() {
                let source = Arc::clone(&table.source);
                reading.ask(move || source.facts(source.columns().find("gain").map_err(|e| e.to_string())?).map_err(|e| e.to_string()));
            }
            if let Some(facts) = reading.poll() {
                *text = Some(format!("{} missing", facts.expect("the sweep reads").missing.get()));
            }
            ui.label(text.as_deref().unwrap_or("reading"));
        },
    );
    h.run_steps(2);
    h.get_by_label("1 missing");
}
