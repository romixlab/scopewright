//! A 3D mouse over the tiles with a chart (DATA-5): the one used last moves, the others stay.

use crate::tiles::{area, areas, at, shown, sweep, table};
use egui::{Event, Modifiers, PointerButton, Pos2, Ui, Vec2, ViewportId, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_dataset::{Column, Columns, Conditions, HeldTable, MemoryGrid, MemoryTable, Role, Values};
use eventfull_dataset_view::{PlotSpec, ValueRange};
use std::sync::Arc;
use std::time::Duration;
use sw_data_ui::{MapView, OpenGrid, PlotView, TableTile};
use sw_panels::puck::{Puck, Seat, give, given};

/// Slid to the left: greater values come in at the right.
const LEFT: Puck = Puck { pan_px_per_s: vec2(-300.0, 0.0), zoom_per_s: 0.0 };
/// Slid down: greater values come in at the top.
const DOWN: Puck = Puck { pan_px_per_s: vec2(0.0, 300.0), zoom_per_s: 0.0 };
const PUSH: Puck = Puck { pan_px_per_s: Vec2::ZERO, zoom_per_s: 4.0 };

/// Three frames with `puck` given before each, and those that its reads take.
fn push<S>(h: &mut Harness<'_, S>, puck: Puck) {
    for _ in 0..3 {
        give(&h.ctx, puck);
        h.step();
    }
    h.run_steps(4);
}

/// Presses and lets go at `at`.
fn click<S>(h: &mut Harness<'_, S>, at: Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(4);
}

/// Moves the pointer off every tile.
fn leave<S>(h: &mut Harness<'_, S>) {
    h.event(Event::PointerGone);
    h.run_steps(2);
}

fn side_by_side(plots: &mut [PlotView; 2], ui: &mut Ui) {
    let [left, right] = plots;
    ui.columns(2, |uis| {
        if let [on_left, on_right] = uis {
            left.ui(on_left);
            right.ui(on_right);
        }
    });
}

fn two() -> Harness<'static, [PlotView; 2]> {
    let sweep = sweep();
    let other = table("other", MemoryTable::sweep());
    shown(|reader| [PlotView::new(reader.clone(), sweep), PlotView::new(reader, other)], side_by_side)
}

fn spec(plot: &PlotView) -> PlotSpec {
    plot.spec().expect("there is something to plot").clone()
}

/// The ends of `range` in decades: the frequency of the sweep has a log axis.
fn decades(range: ValueRange) -> [f64; 2] {
    [range.lo.log10(), range.hi.log10()]
}

fn across(plot: &PlotView) -> Option<ValueRange> {
    spec(plot).bottom.range
}

#[test]
fn the_puck_moves_the_plot_clicked_last_and_not_the_other() {
    let mut h = two();
    let marks = areas(&h);
    assert_eq!(marks.len(), 2, "two plots");
    let before = h.state().each_ref().map(spec);

    click(&mut h, marks[1].center());
    leave(&mut h);
    push(&mut h, LEFT);
    let [left, right] = h.state();
    assert_eq!(spec(left), before[0], "the other stays");
    let slid = across(right).expect("it moved along");
    assert_eq!(spec(right).left, before[1].left, "a slide along leaves the height");

    push(&mut h, PUSH);
    let closer = across(&h.state()[1]).expect("a range");
    assert!(closer.hi - closer.lo < slid.hi - slid.lo, "a push comes closer: {closer:?} from {slid:?}");
    let ([lo, hi], [from, to]) = (decades(closer), decades(slid));
    let off = f64::midpoint(lo, hi) - f64::midpoint(from, to);
    assert!(off.abs() < (to - from) * 0.02, "about the middle: {closer:?} from {slid:?}");
    push(&mut h, DOWN);
    assert!(spec(&h.state()[1]).left.range.is_some(), "across the time it moves the values");

    click(&mut h, marks[0].center());
    let kept = spec(&h.state()[1]);
    push(&mut h, LEFT);
    let [left, right] = h.state();
    assert!(across(left).is_some(), "the one clicked now moves");
    assert_eq!(spec(right), kept);
}

#[test]
fn one_plot_needs_no_click_and_fit_all_takes_it_back() {
    let open = sweep();
    let mut h = shown(|reader| PlotView::new(reader, open), |plot, ui| plot.ui(ui));
    let before = spec(h.state());
    push(&mut h, LEFT);
    assert!(across(h.state()).is_some(), "it moved");
    h.get_by_label("Fit all").click();
    h.run_steps(4);
    assert_eq!(spec(h.state()), before);
}

#[test]
fn a_push_zooms_about_the_pointer_over_the_plot() {
    let open = sweep();
    let mut h = shown(|reader| PlotView::new(reader, open), |plot, ui| plot.ui(ui));
    push(&mut h, LEFT);
    let before = across(h.state()).expect("a range");
    let marks = area(&h, "sweep");
    h.hover_at(marks.left_center() + vec2(1.0, 0.0));
    h.run_steps(2);
    push(&mut h, PUSH);
    let after = across(h.state()).expect("a range");
    let ([lo, hi], [from, to]) = (decades(after), decades(before));
    let long = to - from;
    assert!((lo - from).abs() < long * 0.02, "the end under the pointer stays: {after:?} from {before:?}");
    assert!(to - hi > long * 0.1, "the other comes closer");
}

#[test]
fn a_puck_at_rest_draws_no_frames() {
    let open = sweep();
    let mut h = shown(|reader| PlotView::new(reader, open), |plot, ui| plot.ui(ui));
    push(&mut h, LEFT);
    let moved = spec(h.state());
    h.run_steps(20);
    assert_eq!(spec(h.state()), moved, "nothing moves it on");
    let next = h.output().viewport_output[&ViewportId::ROOT].repaint_delay;
    assert_eq!(next, Duration::MAX);
}

#[test]
fn a_map_moves_within_its_ends() {
    let grid = OpenGrid::new(at("data/efficiency"), Arc::new(MemoryGrid::efficiency()));
    let mut h = shown(|reader| MapView::new(reader, grid), |view, ui| view.ui(ui));
    h.run_steps(8);
    let ranges = |h: &Harness<'_, MapView>| {
        let spec = h.state().spec().expect("a map");
        [spec.across_range, spec.up_range]
    };
    push(&mut h, LEFT);
    assert_eq!(ranges(&h), [None, None], "all of it is shown");
    push(&mut h, PUSH);
    let [Some(across), Some(_)] = ranges(&h) else {
        panic!("a push zooms both axes: {:?}", ranges(&h));
    };
    push(&mut h, LEFT);
    let moved = ranges(&h)[0].expect("a range");
    assert!(moved.lo > across.lo, "{moved:?} from {across:?}");
}

/// What comes back from a filter, in decibels and degrees.
fn reflection() -> MemoryTable {
    let columns = vec![
        Column::number("f", "MHz").role(Role::Independent),
        Column::number("S11", "dB"),
        Column::number("S11 phase", "\u{b0}"),
    ];
    let cells = [[100.0, 200.0, 300.0], [-20.0, -15.0, -3.0], [10.0, 40.0, 80.0]];
    let cells = cells.map(|cells| Values::Numbers(cells.to_vec())).to_vec();
    MemoryTable::new(HeldTable::new(Columns::new(columns).unwrap(), Conditions::default(), cells).unwrap())
}

/// A chart that is always whole keeps the puck from the others while it is the one used last: nobody moves.
#[test]
fn a_smith_chart_takes_the_puck_and_stays() {
    let mut h = shown(
        |reader| TableTile::new(reader, table("run", reflection())),
        |tile: &mut TableTile, ui: &mut Ui| tile.ui(ui),
    );
    h.get_by_label("Chart").click();
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Smith chart").click();
    h.run_steps(6);
    let before = h.state().chart().to_owned();
    push(&mut h, PUSH);
    assert_eq!(h.state().chart(), before);
    give(&h.ctx, PUSH);
    h.step();
    assert_eq!(given(&h.ctx), None, "it took what was given");
}

/// The timeline keeps the puck until a chart beside it is used.
#[test]
fn a_plot_beside_a_timeline_takes_the_puck_once_it_is_clicked() {
    let open = sweep();
    let mut h = shown(
        |reader| (PlotView::new(reader, open), 0_usize),
        |(plot, took): &mut (PlotView, usize), ui| {
            // stands for the timeline, drawn before the plot
            let timeline = Seat::timeline("timeline");
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), egui::Sense::hover());
            *took += usize::from(timeline.take(ui.ctx()).is_some());
            timeline.drawn(ui, rect);
            plot.ui(ui);
        },
    );
    let before = spec(&h.state().0);
    push(&mut h, LEFT);
    assert_eq!((spec(&h.state().0), h.state().1), (before, 3), "the timeline has it");
    let marks = area(&h, "sweep");
    click(&mut h, marks.center());
    push(&mut h, LEFT);
    assert_eq!(h.state().1, 3);
    let moved = spec(&h.state().0);
    assert!(moved.bottom.range.is_some(), "the plot has it");
    click(&mut h, Pos2::new(marks.center().x, 30.0));
    push(&mut h, LEFT);
    assert_eq!((spec(&h.state().0), h.state().1), (moved, 6), "and gives it back");
}
