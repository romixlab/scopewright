//! The plot of a table tile.

use crate::tiles::{area, areas, at, ink, inked, palette, shapes, shown, sweep, table};
use egui::{Event, Label, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Sense, Shape, TouchPhase, Ui, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_dataset::{
    Column, ColumnIndex, Columns, Conditions, DatasetError, HeldTable, MemoryTable, Page, Role, RowCount, RowIndex, TableSource,
    TableState, Values,
};
use eventfull_dataset_view::{Across, AxisLook, ColumnLimit, CurveSpec, Drawn, Limits, PlotSpec, Scale, Side, ValueRange};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use sw_fields_ui::DraggedField;
use sw_plot_ui::{OpenTable, Overlay, Picked, PlotView, Reader};
use sw_session_host::{HeldTasks, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ve_theme::Tokens;

/// The rings round a row that is picked, and round the one under the pointer, in points.
const PICKED: f32 = 7.0;
const POINTED: f32 = 5.0;

/// Columns of numbers, by name, unit, role and cells.
fn numbers(columns: Vec<(&str, &str, Role, Vec<f64>)>) -> MemoryTable {
    let heads = columns.iter().map(|(name, unit, role, _)| Column::number(name, unit).role(role.clone())).collect();
    let cells = columns.into_iter().map(|(.., cells)| Values::Numbers(cells)).collect();
    MemoryTable::new(HeldTable::new(Columns::new(heads).unwrap(), Conditions::default(), cells).unwrap())
}

/// Ten rows along `supply` from 0 to 9 V: `current` rises with it from 0 to 9 A, `ripple` falls, `offset` goes from
/// -5 to 4 V, `bias` is twice the current.
fn ten() -> MemoryTable {
    let of = |f: fn(f64) -> f64| (0..10).map(|row| f(f64::from(row))).collect::<Vec<_>>();
    numbers(vec![
        ("supply", "V", Role::Independent, of(|v| v)),
        ("current", "A", Role::Measured, of(|v| v)),
        ("ripple", "mV", Role::Measured, of(|v| 10.0 - v)),
        ("offset", "V", Role::Measured, of(|v| v - 5.0)),
        ("bias", "A", Role::Measured, of(|v| 2.0 * v)),
    ])
}

fn curve(column: &str, side: Side, drawn: Drawn) -> CurveSpec {
    CurveSpec { column: column.to_owned(), side, drawn }
}

fn along(column: &str, curves: Vec<CurveSpec>) -> PlotSpec {
    PlotSpec {
        across: Across::Column(column.to_owned()),
        curves,
        ..PlotSpec::default()
    }
}

/// `current` alone over `supply`.
fn single() -> PlotSpec {
    along("supply", vec![curve("current", Side::Left, Drawn::Line)])
}

/// A window with the plot of `table`, of `spec` where it is given.
fn window(table: OpenTable, spec: Option<PlotSpec>) -> Harness<'static, PlotView> {
    let make = move |reader| {
        let mut plot = PlotView::new(reader, table);
        if let Some(spec) = spec {
            plot.set_spec(spec);
        }
        plot
    };
    shown(make, |plot, ui| plot.ui(ui))
}

/// [window], whose reads end only with [end_reads].
fn held_window(table: OpenTable, spec: PlotSpec) -> (Harness<'static, PlotView>, Arc<HeldTasks>) {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let held = Arc::new(HeldTasks::new("sw-data-read", Arc::new(Threads)));
    let mut plot = PlotView::new(Reader::new(runtime, held.clone()), table);
    plot.set_spec(spec);
    let mut h = sw_ui_testkit::settled(vec2(900.0, 600.0), manual, |plot: &mut PlotView, ui| plot.ui(ui), plot);
    end_reads(&mut h, &held);
    (h, held)
}

/// Ends the reads that run, and those that follow them.
fn end_reads(h: &mut Harness<'_, PlotView>, held: &HeldTasks) {
    h.run_steps(4);
    while let Some(read) = held.take() {
        futures_lite::future::block_on(read);
        h.run_steps(4);
    }
}

/// Where a value of `ten` lies in an area that fits 0 to 9 both ways, with a twentieth of room beside them.
fn spot(area: Rect, across: f32, up: f32) -> Pos2 {
    let share = |value: f32| (value + 0.45) / 9.9;
    pos2(area.left() + share(across) * area.width(), area.bottom() - share(up) * area.height())
}

fn hover<S>(h: &mut Harness<'_, S>, to: Pos2) {
    h.hover_at(to);
    h.run_steps(4);
}

fn wheel<S>(h: &mut Harness<'_, S>, at: Pos2, delta: Vec2) {
    turn(h, at, delta, Modifiers::NONE);
}

/// Turns the wheel at `at` by `delta` with `modifiers` held.
fn turn<S>(h: &mut Harness<'_, S>, at: Pos2, delta: Vec2, modifiers: Modifiers) {
    hover(h, at);
    h.event(Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: MouseWheelUnit::Point,
        delta,
        phase: TouchPhase::Move,
        modifiers,
    });
    h.run_steps(20);
}

fn button<S>(h: &mut Harness<'_, S>, at: Pos2, pressed: bool, modifiers: Modifiers) {
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers });
    h.step();
}

/// Drags from `from` to `to` with `modifiers` held.
fn drag<S>(h: &mut Harness<'_, S>, from: Pos2, to: Pos2, modifiers: Modifiers) {
    hover(h, from);
    h.event(Event::ModifiersChanged(modifiers));
    button(h, from, true, modifiers);
    h.hover_at(from.lerp(to, 0.5));
    h.hover_at(to);
    h.step();
    button(h, to, false, modifiers);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(4);
}

fn click<S>(h: &mut Harness<'_, S>, at: Pos2) {
    hover(h, at);
    button(h, at, true, Modifiers::NONE);
    button(h, at, false, Modifiers::NONE);
    h.run_steps(4);
}

fn double_click<S>(h: &mut Harness<'_, S>, at: Pos2) {
    // a step of the harness is a quarter of a second
    h.ctx.options_mut(|options| options.input_options.max_double_click_delay = 1.0);
    hover(h, at);
    for pressed in [true, false, true, false] {
        button(h, at, pressed, Modifiers::NONE);
    }
    h.run_steps(4);
}

/// Clicks the control `label`, such as a line of a menu.
fn press<S>(h: &mut Harness<'_, S>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn says<S>(h: &Harness<'_, S>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

fn spec(h: &Harness<'_, PlotView>) -> PlotSpec {
    h.state().spec().expect("there is something to plot").clone()
}

fn span(range: Option<ValueRange>) -> f64 {
    range.map(|range| range.hi - range.lo).expect("the axis is zoomed")
}

/// The lines of the curves: the corners of what is drawn in the colour of each, and that colour.
fn lines<S>(h: &Harness<'_, S>) -> Vec<(Vec<Pos2>, egui::Color32)> {
    let Some(area) = areas(h).into_iter().next() else {
        return Vec::new();
    };
    let inks = palette(h).series.map(ink);
    let drawn = inks.into_iter().map(|ink| (inked(h, area, ink), ink));
    drawn.filter(|(corners, _)| !corners.is_empty()).collect()
}

/// The middles of the rings of `radius`; one ring may be two circles, the wider one in the colour of the ground.
fn rings<S>(h: &Harness<'_, S>, radius: f32) -> Vec<Pos2> {
    let mut middles = Vec::new();
    for shape in shapes(h) {
        if let Shape::Circle(circle) = shape
            && circle.radius == radius
            && circle.stroke.width > 0.0
            && !middles.contains(&circle.center)
        {
            middles.push(circle.center);
        }
    }
    middles
}

/// How much is drawn: the shapes, and the corners of those that are meshes.
fn drawn<S>(h: &Harness<'_, S>) -> usize {
    let size = |shape: &Shape| if let Shape::Mesh(mesh) = shape { mesh.vertices.len() } else { 1 };
    shapes(h).iter().map(size).sum()
}

fn picked<S>(h: &Harness<'_, S>, name: &str) -> Vec<Range<u64>> {
    let picked = Picked::of(&h.ctx, &at(&format!("data/{name}")));
    picked.rows().iter().map(|rows| rows.start.get()..rows.end.get()).collect()
}

fn pick(h: &Harness<'_, PlotView>, name: &str, rows: Range<u64>) {
    let mut picked = Picked::default();
    picked.add_rows(RowIndex::new(rows.start)..RowIndex::new(rows.end));
    picked.give(&h.ctx, &at(&format!("data/{name}")));
}

/// A table whose rows come, and whose reads fail, as the test says.
struct Live {
    whole: MemoryTable,
    rows: AtomicU64,
    is_broken: AtomicBool,
}

impl Live {
    fn new(whole: MemoryTable, rows: u64) -> Arc<Self> {
        Arc::new(Self {
            whole,
            rows: AtomicU64::new(rows),
            is_broken: AtomicBool::new(false),
        })
    }

    fn open(self: &Arc<Self>, name: &str) -> OpenTable {
        OpenTable::new(at(&format!("data/{name}")), Arc::clone(self) as Arc<dyn TableSource>)
    }
}

impl TableSource for Live {
    fn columns(&self) -> &Columns {
        self.whole.columns()
    }

    fn conditions(&self) -> &Conditions {
        self.whole.conditions()
    }

    fn row_count(&self) -> RowCount {
        RowCount::new(self.rows.load(Ordering::Relaxed))
    }

    fn rows(&self, columns: &[ColumnIndex], rows: Range<RowIndex>) -> Result<Page, DatasetError> {
        if self.is_broken.load(Ordering::Relaxed) {
            return Err(DatasetError::Damaged("row 3 is gone".to_owned()));
        }
        let end = RowIndex::new(rows.end.get().min(self.row_count().get()));
        self.whole.rows(columns, rows.start.min(end)..end)
    }

    fn state(&self) -> TableState {
        TableState::Growing
    }
}

#[test]
fn a_table_opens_with_the_plot_its_columns_choose() {
    let mut h = window(sweep(), None);
    h.get_by_label("Left: gain (dB)");
    h.get_by_label("Right: phase (°)");
    h.get_by_label("Across: frequency (Hz)");
    assert!(!lines(&h).is_empty());
    h.snapshot_options("data_plot", &sw_ui_testkit::snapshot_options());
}

/// The numbers written beside `area`, at its left or at its right, with the height of their middles.
fn numbers_beside<S>(h: &Harness<'_, S>, area: Rect, side: Side) -> Vec<(f32, f32)> {
    let number = |shape| {
        let Shape::Text(text) = shape else {
            return None;
        };
        let place = Rect::from_min_size(text.pos, text.galley.size());
        let is_beside = match side {
            Side::Left => place.right() <= area.left(),
            Side::Right => place.left() >= area.right(),
        };
        let is_here = is_beside && area.y_range().contains(place.center().y);
        // the unit stands at the highest number
        let number = text.galley.text().split(' ').next()?;
        Some((number.parse().ok().filter(|_| is_here)?, place.center().y))
    };
    shapes(h).into_iter().filter_map(number).collect()
}

#[test]
fn every_line_of_an_axis_that_stands_has_its_number_and_lies_where_that_value_is() {
    let two = vec![curve("current", Side::Left, Drawn::Line), curve("bias", Side::Right, Drawn::Line)];
    let mut h = window(table("ten", ten()), Some(along("supply", two)));
    press(&mut h, "Fine lines");
    let area = area(&h, "ten");
    // a line across begins at the left end of the area, where no upright one stands; the one along the upper edge is no value:
    // it closes the side that has no axis
    let [zero, main, _] = palette(&h).grid.map(ink);
    let mut ends: Vec<f32> = [zero, main]
        .into_iter()
        .flat_map(|ink| inked(&h, area, ink))
        .filter(|at| at.x < area.left() + 1.0 && at.y > area.top() + 1.5)
        .map(|at| at.y)
        .collect();
    ends.sort_by(f32::total_cmp);
    ends.dedup_by(|next, before| (*next - *before).abs() < 2.0);
    let lines = ends;
    let left = numbers_beside(&h, area, Side::Left);
    assert!(left.len() > 2, "{left:?}");
    assert_eq!(left.len(), lines.len(), "a number for each line: {left:?}, {lines:?}");
    for (value, middle) in left {
        assert!((middle - spot(area, 0.0, value).y).abs() < 1.5, "{value} stands at {middle}");
        assert!(lines.iter().any(|line| (line - middle).abs() < 1.5), "{value} has a line");
    }
    // the bias is twice the current, so its axis goes to twice as much
    let right = numbers_beside(&h, area, Side::Right);
    assert!(right.len() > 2, "{right:?}");
    for (value, middle) in right {
        assert!((middle - spot(area, 0.0, value / 2.0).y).abs() < 1.5, "{value} stands at {middle}");
    }
}

#[test]
fn the_zoom_key_and_the_wheel_zoom_across_about_the_pointer() {
    let mut h = window(table("ten", ten()), Some(single()));
    let at = spot(area(&h, "ten"), 3.0, 6.0);
    turn(&mut h, at, vec2(0.0, 120.0), Modifiers::COMMAND);
    let zoomed = spec(&h);
    let across = zoomed.bottom.range.unwrap();
    assert!(across.hi - across.lo < 7.0, "{across:?}");
    assert_eq!(zoomed.left.range, None, "the wheel zooms what lies across, as it zooms time");
    let area = area(&h, "ten");
    let value = across.lo + f64::from((at.x - area.left()) / area.width()) * (across.hi - across.lo);
    assert!((value - 3.0).abs() < 0.2, "3 V stays under the pointer, not {value}");
    // the along key moves it
    turn(&mut h, at, vec2(0.0, -60.0), Modifiers::SHIFT);
    let moved = spec(&h).bottom.range.unwrap();
    assert!((moved.lo - across.lo).abs() > 0.1, "{moved:?} moved from {across:?}");
    assert!((span(Some(moved)) - span(Some(across))).abs() < 1e-6);
}

#[test]
fn a_plain_wheel_is_the_pages_until_an_axis_at_a_side_has_a_range() {
    let mut h = window(table("ten", ten()), Some(single()));
    let at = area(&h, "ten").center();
    wheel(&mut h, at, vec2(0.0, 60.0));
    assert_eq!(spec(&h), single());
    let mut near = single();
    near.left.range = Some(ValueRange { lo: 2.0, hi: 4.0 });
    h.state_mut().set_spec(near);
    h.run_steps(3);
    wheel(&mut h, at, vec2(0.0, 60.0));
    let up = spec(&h).left.range.unwrap();
    assert!(up.lo > 2.0 && (up.hi - up.lo - 2.0).abs() < 1e-6, "turned up shows what is above: {up:?}");
}

#[test]
fn the_row_under_the_pointer_has_a_card_beside_its_column() {
    let mut h = window(table("ten", ten()), Some(single()));
    assert!(h.query_by_label("Row 4").is_none());
    let at = spot(area(&h, "ten"), 3.0, 3.0);
    hover(&mut h, at);
    let card = h.get_by_label("Row 4").rect();
    h.get_by_label("supply");
    h.get_by_label("current");
    assert!(card.left() > at.x || card.right() < at.x, "it hides no point of the row: {card:?}");
    hover(&mut h, at + vec2(2.0, 2.0));
    assert_eq!(h.get_by_label("Row 4").rect(), card, "it stands still at one row");
    let off = spot(area(&h, "ten"), 1.0, 8.0);
    hover(&mut h, off);
    assert!(h.query_by_label("Row 4").is_none(), "it goes with the row");
}

#[test]
fn a_power_of_ten_has_its_raised_minus() {
    let h = window(table("ten", ten()), Some(single()));
    let size = egui::FontId::proportional(12.0);
    for letter in "10⁻⁶".chars() {
        let has = h.ctx.fonts_mut(|fonts| fonts.has_glyph(&size, letter));
        assert!(has, "a glyph for {letter}");
    }
}

#[test]
fn a_button_turns_the_fine_lines_off_and_on() {
    let mut h = window(table("ten", ten()), Some(single()));
    let with = drawn(&h);
    press(&mut h, "Fine lines");
    let without = drawn(&h);
    assert!(without < with, "{without} of {with} are left");
    press(&mut h, "Fine lines");
    assert_eq!(drawn(&h), with);
}

#[test]
fn the_wheel_over_an_axis_zooms_that_one() {
    let mut h = window(table("ten", ten()), None);
    let strip = h.get_by_label("Bottom axis").rect().center();
    wheel(&mut h, strip, vec2(0.0, 120.0));
    let spec = spec(&h);
    assert!(span(spec.bottom.range) < 9.0);
    assert_eq!([spec.left.range, spec.right.range], [None, None]);
}

#[test]
fn an_axis_is_stretched_by_dragging_and_fits_after_a_double_click() {
    let mut h = window(table("ten", ten()), None);
    let strip = h.get_by_label("Left axis").rect().center();
    drag(&mut h, strip, strip - vec2(0.0, 80.0), Modifiers::NONE);
    assert!(span(spec(&h).left.range) < 6.0, "up stretches");
    assert_eq!(spec(&h).bottom.range, None);
    double_click(&mut h, strip);
    assert_eq!(spec(&h).left.range, None);
}

#[test]
fn a_drag_pans_and_a_double_click_fits_all() {
    let mut h = window(table("ten", ten()), Some(single()));
    let from = spot(area(&h, "ten"), 7.0, 2.0);
    drag(&mut h, from, from + vec2(-100.0, 50.0), Modifiers::NONE);
    let panned = spec(&h);
    let (across, up) = (panned.bottom.range.unwrap(), panned.left.range.unwrap());
    assert!((across.hi - across.lo - 9.9).abs() < 1e-6, "a pan keeps the span: {across:?}");
    assert!(across.lo > 0.3, "what is right came in: {across:?}");
    assert!(up.lo > 0.0, "what is above came in: {up:?}");
    double_click(&mut h, from);
    assert_eq!(spec(&h), single());
    assert!(picked(&h, "ten").is_empty(), "it was no click on a point");
}

#[test]
fn fit_all_says_why_it_is_off_and_fits_when_it_is_on() {
    let mut h = window(table("ten", ten()), Some(single()));
    assert!(h.get_by_label("Fit all").accesskit_node().is_disabled());
    h.get_by_label("Fit all").hover();
    h.run_steps(6);
    assert!(says(&h, "every axis fits already"));
    let at = area(&h, "ten").center();
    turn(&mut h, at, vec2(0.0, 120.0), Modifiers::COMMAND);
    press(&mut h, "Fit all");
    assert_eq!(spec(&h), single());
}

#[test]
fn a_zoom_that_can_not_be_read_keeps_the_older_points_and_offers_to_read_again() {
    let live = Live::new(ten(), 10);
    let mut h = window(live.open("ten"), Some(single()));
    live.is_broken.store(true, Ordering::Relaxed);
    let at = area(&h, "ten").center();
    turn(&mut h, at, vec2(0.0, 60.0), Modifiers::COMMAND);
    assert!(says(&h, "row 3 is gone"));
    assert!(!lines(&h).is_empty(), "the older points stay");
    live.is_broken.store(false, Ordering::Relaxed);
    press(&mut h, "Read again");
    h.run_steps(3);
    assert!(!says(&h, "row 3 is gone"));
}

/// The plot of `ten` under heads of columns to drag: two of its own, one of another table.
fn with_heads() -> Harness<'static, PlotView> {
    let heads = [("offset", "ten"), ("bias", "ten"), ("loss", "other")];
    let ui = move |plot: &mut PlotView, ui: &mut Ui| {
        ui.horizontal(|ui| {
            for (column, table) in heads {
                let head = ui.add(Label::new(format!("Head of {column}")).selectable(false).sense(Sense::drag()));
                head.dnd_set_drag_payload(DraggedField::of_column(&at(&format!("data/{table}")), column).expect("a short name"));
            }
        });
        plot.ui(ui);
    };
    shown(|reader| PlotView::new(reader, table("ten", ten())), ui)
}

/// Drags the head of `column` over the axis `axis` and holds it there.
fn hold(h: &mut Harness<'_, PlotView>, column: &str, axis: &str) -> Pos2 {
    let from = h.get_by_label(&format!("Head of {column}")).rect().center();
    let to = h.get_by_label(axis).rect().center();
    hover(h, from);
    button(h, from, true, Modifiers::NONE);
    h.hover_at(from + vec2(0.0, 12.0));
    h.hover_at(to);
    h.run_steps(2);
    to
}

/// How many axes are lit.
fn lit(h: &Harness<'_, PlotView>) -> usize {
    let accent = Tokens::of(&h.ctx, h.ctx.theme()).colors.accent;
    let is_lit = |shape: &Shape| matches!(shape, Shape::Rect(rect) if rect.stroke.color == accent && rect.stroke.width > 0.0);
    shapes(h).iter().filter(|shape| is_lit(shape)).count()
}

#[test]
fn a_dragged_column_lights_the_axes_that_take_it_and_is_dropped_on_one() {
    let mut h = with_heads();
    assert_eq!(lit(&h), 0);
    // V goes with the mV of the right axis and across, not with the A of the left one
    let to = hold(&mut h, "offset", "Right axis");
    assert_eq!(lit(&h), 2);
    assert!(says(&h, "Let go to put offset on the right axis."));
    h.drop_at(to);
    h.run_steps(4);
    assert_eq!(spec(&h).curves.last(), Some(&curve("offset", Side::Right, Drawn::Line)));
    assert_eq!(lit(&h), 0);
}

#[test]
fn an_axis_that_does_not_take_a_dragged_column_says_why() {
    let mut h = with_heads();
    let before = spec(&h);
    let to = hold(&mut h, "offset", "Left axis");
    assert!(says(&h, "The left axis does not take offset:"));
    assert!(says(&h, "does not go with A"));
    h.drop_at(to);
    h.run_steps(4);
    assert_eq!(spec(&h), before);
    let to = hold(&mut h, "loss", "Bottom axis");
    assert_eq!(lit(&h), 0);
    assert!(says(&h, "That column is of another table."));
    h.drop_at(to);
    h.run_steps(4);
    assert_eq!(spec(&h), before);
}

#[test]
fn a_column_dropped_across_lies_across() {
    let mut h = with_heads();
    let to = hold(&mut h, "bias", "Bottom axis");
    h.drop_at(to);
    h.run_steps(4);
    assert_eq!(spec(&h).across, Across::Column("bias".to_owned()));
    h.get_by_label("Across: bias (A)");
}

#[test]
fn the_menu_of_an_axis_lists_every_column_and_says_why_one_is_off() {
    let mut h = window(table("ten", ten()), None);
    press(&mut h, "Left: current (A)");
    for (column, is_off) in [
        ("supply (V)", true),
        ("current (A)", false),
        ("ripple (mV)", true),
        ("offset (V)", true),
        ("bias (A)", false),
    ] {
        assert_eq!(h.get_by_label(column).accesskit_node().is_disabled(), is_off, "{column}");
    }
    h.get_by_label("offset (V)").hover();
    h.run_steps(6);
    assert!(says(&h, "does not go with A"));
    press(&mut h, "bias (A)");
    assert_eq!(spec(&h).curves.last(), Some(&curve("bias", Side::Left, Drawn::Line)));
}

#[test]
fn the_menu_of_an_axis_sets_its_scale_and_fits_it() {
    let mut h = window(table("ten", ten()), Some(single()));
    press(&mut h, "Across: supply (V)");
    press(&mut h, "Log");
    assert_eq!(spec(&h).bottom.scale, Scale::Log);
    let strip = h.get_by_label("Bottom axis").rect().center();
    wheel(&mut h, strip, vec2(0.0, 100.0));
    assert!(spec(&h).bottom.range.is_some());
    press(&mut h, "Across: supply (V)");
    press(&mut h, "Fit");
    assert_eq!(spec(&h).bottom, AxisLook { scale: Scale::Log, range: None });
    press(&mut h, "Across: supply (V)");
    press(&mut h, "Rows in order");
    assert_eq!((spec(&h).across, spec(&h).bottom.scale), (Across::Rows, Scale::Linear));
    press(&mut h, "Across: rows in order");
    assert!(h.get_by_label("Log").accesskit_node().is_disabled(), "rows have no log axis");
}

#[test]
fn a_curve_changes_its_look_goes_to_the_other_side_and_leaves() {
    let two = vec![curve("current", Side::Left, Drawn::Line), curve("bias", Side::Left, Drawn::Line)];
    let mut h = window(table("ten", ten()), Some(along("supply", two)));
    press(&mut h, "bias");
    press(&mut h, "Points");
    assert_eq!(spec(&h).curves[1], curve("bias", Side::Left, Drawn::Points));
    press(&mut h, "bias");
    press(&mut h, "Move to the right axis");
    assert_eq!(spec(&h).curves[1], curve("bias", Side::Right, Drawn::Points));
    h.get_by_label("Right: bias (A)");
    press(&mut h, "bias");
    press(&mut h, "Remove");
    assert_eq!(spec(&h).curves, [curve("current", Side::Left, Drawn::Line)]);
    press(&mut h, "Left: current (A)");
    press(&mut h, "Curve current");
    assert!(h.get_by_label("Remove").accesskit_node().is_disabled(), "the last one stays");
}

#[test]
fn error_bars_reach_as_far_as_their_column_says() {
    let table_of = |is_off: bool| {
        let role = if is_off { Role::ErrorOf("gain".to_owned()) } else { Role::Measured };
        numbers(vec![
            ("time constant", "s", Role::Independent, vec![0.0, 4.5, 9.0]),
            ("gain", "dB", Role::Measured, vec![0.0, 4.5, 9.0]),
            ("spread", "dB", role, vec![1.0, 1.0, 1.0]),
        ])
    };
    let uprights = |is_off: bool| {
        let spec = along("time constant", vec![curve("gain", Side::Left, Drawn::Line)]);
        let h = window(table("gains", table_of(is_off)), Some(spec));
        let area = area(&h, "gains");
        let (top, foot) = (spot(area, 4.5, 5.5), spot(area, 4.5, 3.5));
        let corners = inked(&h, area, ink(palette(&h).series[0]));
        let is_at = |end: Pos2| corners.iter().any(|corner| (corner.y - end.y).abs() < 1.5 && (corner.x - end.x).abs() < 5.0);
        is_at(top) && is_at(foot)
    };
    assert!(uprights(true));
    assert!(!uprights(false));
}

#[test]
fn values_a_log_axis_has_no_place_for_are_counted_in_words() {
    let mut spec = along("supply", vec![curve("offset", Side::Left, Drawn::Line)]);
    spec.left.scale = Scale::Log;
    let mut h = window(table("ten", ten()), Some(spec));
    h.get_by_label("6 values at or below 0 have no place on the log axis of offset (V).");
    let mut spec = single();
    spec.left.scale = Scale::Log;
    h.state_mut().set_spec(spec);
    h.run_steps(4);
    h.get_by_label("1 value at or below 0 has no place on the log axis of current (A).");
}

#[test]
fn the_point_under_the_pointer_says_its_row_and_values_and_a_click_picks_it() {
    let mut h = window(table("ten", ten()), Some(single()));
    let at = spot(area(&h, "ten"), 3.0, 3.0);
    hover(&mut h, at + vec2(2.0, 2.0));
    h.get_by_label("Row 4: supply 3 V, current 3 A");
    let ring = rings(&h, POINTED);
    assert_eq!(ring.len(), 1);
    assert!(ring[0].distance(at) < 1.0, "the ring is round the point, not the pointer");
    assert!(picked(&h, "ten").is_empty());
    click(&mut h, at);
    assert_eq!(picked(&h, "ten"), [3..4]);
    let away = spot(area(&h, "ten"), 1.0, 8.0);
    hover(&mut h, away);
    assert!(rings(&h, POINTED).is_empty());
    h.get_by_label("1 row picked.");
}

#[test]
fn a_missing_value_is_said_and_an_error_too() {
    let columns = vec![
        ("supply", "V", Role::Independent, vec![0.0, 4.5, 9.0]),
        ("current", "A", Role::Measured, vec![0.0, 4.5, 9.0]),
        ("loss", "W", Role::Measured, vec![1.0, f64::NAN, 2.0]),
        ("spread", "A", Role::ErrorOf("current".to_owned()), vec![0.1, 0.25, 0.1]),
    ];
    let spec = along(
        "supply",
        vec![
            curve("current", Side::Left, Drawn::Points),
            curve("loss", Side::Right, Drawn::Points),
        ],
    );
    let mut h = window(table("loads", numbers(columns)), Some(spec));
    let at = spot(area(&h, "loads"), 4.5, 4.5);
    hover(&mut h, at);
    h.get_by_label("Row 2: supply 4.5 V, current 4.5 A ± 0.25 A, loss missing");
}

#[test]
fn a_row_pointed_at_in_another_tile_of_the_table_lights_here() {
    let make = |reader: sw_plot_ui::Reader| {
        let table = table("ten", ten());
        [PlotView::new(reader.clone(), table.clone()), PlotView::new(reader, table)].map(|mut plot| {
            plot.set_spec(single());
            plot
        })
    };
    let mut h = shown(make, |plots, ui| {
        ui.columns(2, |columns| {
            for (plot, ui) in plots.iter_mut().zip(columns) {
                plot.ui(ui);
            }
        });
    });
    h.run_steps(4);
    let first = areas(&h)[0];
    hover(&mut h, spot(first, 6.0, 6.0));
    assert_eq!(h.get_all_by_label("Row 7: supply 6 V, current 6 A").count(), 2);
    assert_eq!(rings(&h, POINTED).len(), 2);
}

#[test]
fn rows_picked_elsewhere_are_marked_also_where_the_curve_left_them_out() {
    let rows = 50_000_u32;
    let of = |f: fn(f64) -> f64| (0..rows).map(|row| f(f64::from(row))).collect::<Vec<_>>();
    let wave = numbers(vec![
        ("place", "mm", Role::Independent, of(|v| v)),
        ("height", "um", Role::Measured, of(|v| (v / 500.0).sin())),
    ]);
    let mut h = window(table("wave", wave), None);
    pick(&h, "wave", 20_123..20_124);
    h.run_steps(4);
    let area = area(&h, "wave");
    let across = area.left() + area.width() * (20_123.0 / 49_999.0 + 0.05) / 1.1;
    let ring = rings(&h, PICKED);
    assert_eq!(ring.len(), 1);
    assert!((ring[0].x - across).abs() < 1.0, "{ring:?} is at {across}");
    pick(&h, "wave", 0..20_000);
    h.run_steps(4);
    h.get_by_label("20000 rows picked.");
    assert!(rings(&h, PICKED).len() > 10, "of many rows those drawn are marked");
}

#[test]
fn a_box_dragged_with_shift_picks_its_rows() {
    let mut h = window(table("ten", ten()), Some(single()));
    let area = area(&h, "ten");
    drag(&mut h, spot(area, 1.5, 7.5), spot(area, 5.5, 0.5), Modifiers::SHIFT);
    assert_eq!(picked(&h, "ten"), [2..6]);
    assert_eq!(spec(&h), single(), "a box does not pan");
    let both = Modifiers { command: true, ctrl: true, shift: true, ..Modifiers::NONE };
    drag(&mut h, spot(area, 7.5, 7.5), spot(area, 8.5, 8.5), both);
    assert_eq!(picked(&h, "ten"), [2..6, 8..9], "with the command key it adds");
    drag(&mut h, spot(area, 0.5, 8.0), spot(area, 1.5, 9.0), Modifiers::SHIFT);
    assert!(picked(&h, "ten").is_empty(), "a box without a point picks none");
}

#[test]
fn a_legend_is_there_only_where_there_are_curves_to_tell_apart() {
    let mut h = window(table("ten", ten()), Some(single()));
    assert!(h.query_by_label("current").is_none());
    let two = vec![curve("current", Side::Left, Drawn::Line), curve("bias", Side::Left, Drawn::Line)];
    h.state_mut().set_spec(along("supply", two));
    h.run_steps(4);
    h.get_by_label("current");
    h.get_by_label("bias");
    let inks: Vec<_> = lines(&h).into_iter().map(|(_, ink)| ink).collect();
    assert_eq!(inks.len(), 2);
    assert_ne!(inks[0], inks[1]);
}

#[test]
fn overlays_are_drawn_and_named_even_when_their_tables_are_called_the_same() {
    let hot = |legend: &str, warm: f64| Overlay {
        legend: legend.to_owned(),
        table: table("load", MemoryTable::load_sweep(warm)),
    };
    let spec = along("load current", vec![curve("loss", Side::Left, Drawn::Line)]);
    let mut h = window(table("load", MemoryTable::load_sweep(25.0)), Some(spec.clone()));
    h.state_mut().set_overlays("25 °C".to_owned(), vec![hot("60 °C", 60.0), hot("85 °C", 85.0)]);
    h.run_steps(4);
    for legend in ["25 °C", "60 °C", "85 °C"] {
        h.get_by_label(legend);
    }
    assert_eq!(lines(&h).len(), 3);
    assert_eq!(spec_of(&h), spec, "the overlays are not in the spec");
    h.state_mut().set_overlays(String::new(), Vec::new());
    h.run_steps(4);
    assert_eq!(lines(&h).len(), 1);
    assert!(h.query_by_label("25 °C").is_none());
}

/// [spec] by another name, for a test with a `spec` of its own.
fn spec_of(h: &Harness<'_, PlotView>) -> PlotSpec {
    spec(h)
}

#[test]
fn an_overlay_that_does_not_fit_is_named_with_the_reason() {
    let mut h = window(table("ten", ten()), Some(single()));
    let volts = numbers(vec![
        ("supply", "V", Role::Independent, vec![1.0, 2.0]),
        ("current", "V", Role::Measured, vec![1.0, 2.0]),
    ]);
    let overlays = vec![
        Overlay { legend: "older".to_owned(), table: table("older", volts) },
        Overlay { legend: "sweep".to_owned(), table: sweep() },
    ];
    h.state_mut().set_overlays("now".to_owned(), overlays);
    h.run_steps(4);
    assert!(says(&h, "older is not drawn:"));
    assert!(says(&h, "sweep is not drawn:"));
    assert_eq!(lines(&h).len(), 1, "the plot's own table is drawn all the same");
}

#[test]
fn a_frame_without_a_change_reads_nothing() {
    let source = Arc::new(ten());
    let open = OpenTable::new(at("data/ten"), Arc::clone(&source) as Arc<dyn TableSource>);
    let overlay = Overlay { legend: "older".to_owned(), table: table("older", ten()) };
    let mut h = shown(
        |reader| PlotView::new(reader, open),
        move |plot, ui| {
            plot.set_overlays("now".to_owned(), vec![overlay.clone()]);
            plot.ui(ui);
        },
    );
    h.run_steps(4);
    let read = source.cells_read();
    h.run_steps(20);
    assert_eq!(source.cells_read(), read);
}

#[test]
fn a_long_table_draws_no_more_shapes_than_the_width_asks_for() {
    let rows = 60_000_u32;
    // rows in no order, as a scatter has them
    let places: Vec<f64> = (0..rows).map(|row| f64::from(row.wrapping_mul(2_654_435_761) >> 8)).collect();
    let values: Vec<f64> = (0..rows).map(|row| f64::from(row.wrapping_mul(1_103_515_245) >> 8)).collect();
    let cloud = numbers(vec![
        ("place", "mm", Role::Independent, places),
        ("height", "um", Role::Measured, values),
        ("spread", "um", Role::ErrorOf("height".to_owned()), vec![1e5; rows as usize]),
    ]);
    let mut h = window(table("cloud", cloud), None);
    for drawn in [Drawn::Line, Drawn::Points, Drawn::LineAndPoints, Drawn::Bars] {
        for across in [Across::Column("place".to_owned()), Across::Rows] {
            let curves = vec![curve("height", Side::Left, drawn)];
            h.state_mut().set_spec(PlotSpec { across, curves, ..PlotSpec::default() });
            h.run_steps(4);
            let count = shapes(&h).len();
            assert!(count < 2 * 900, "{count} shapes for {drawn:?}");
        }
    }
}

#[test]
fn a_table_that_grows_shows_its_new_rows() {
    let live = Live::new(ten(), 0);
    let mut h = window(live.open("ten"), Some(single()));
    assert!(says(&h, "No rows yet."));
    live.rows.store(1, Ordering::Relaxed);
    h.run_steps(4);
    assert!(says(&h, "The table has one row"));
    live.rows.store(10, Ordering::Relaxed);
    h.run_steps(4);
    let at = spot(area(&h, "ten"), 9.0, 9.0);
    hover(&mut h, at);
    h.get_by_label("Row 10: supply 9 V, current 9 A");
}

#[test]
fn a_table_with_nothing_to_draw_says_so() {
    let texts = Columns::new(vec![Column::label("board")]).unwrap();
    let texts = HeldTable::new(texts, Conditions::default(), vec![Values::Texts(vec![Some("B3".into())])]).unwrap();
    let h = window(table("boards", MemoryTable::new(texts)), None);
    assert!(says(&h, "no measured column of numbers"));
    assert!(h.state().spec().is_none());

    let empty = numbers(vec![("supply", "V", Role::Independent, vec![]), ("current", "A", Role::Measured, vec![])]);
    assert!(says(&window(table("empty", empty), None), "This table has no rows"));

    let gone = vec![f64::NAN; 3];
    let missing = numbers(vec![
        ("supply", "V", Role::Independent, vec![1.0, 2.0, 3.0]),
        ("current", "A", Role::Measured, gone),
    ]);
    window(table("missing", missing), None).get_by_label("Every value of current (A) is missing.");
}

#[test]
fn a_plot_that_does_not_fit_the_table_says_why_and_offers_the_first_one() {
    let mut h = window(table("ten", ten()), Some(along("supply", vec![curve("torque", Side::Left, Drawn::Line)])));
    assert!(says(&h, "This plot does not fit the table."));
    assert!(says(&h, "torque"));
    press(&mut h, "Plot the first columns");
    h.run_steps(3);
    assert_eq!(spec(&h).curves[0], curve("current", Side::Left, Drawn::Line));
    assert!(!lines(&h).is_empty());
}

#[test]
fn a_name_that_does_not_show_is_written_out() {
    let odd = numbers(vec![
        ("supply", "V", Role::Independent, vec![1.0, 2.0]),
        ("cur\u{202e}rent", "A", Role::Measured, vec![1.0, 2.0]),
    ]);
    let h = window(table("odd", odd), None);
    assert!(h.query_all_by_label_contains("\u{202e}").next().is_none());
    assert!(says(&h, "Left: cur"));
}

#[test]
fn both_themes_draw_with_their_own_colours() {
    let mut h = window(table("ten", ten()), Some(single()));
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        h.ctx.set_theme(theme);
        h.run_steps(3);
        let ink = Tokens::of(&h.ctx, theme).colors.cat[0];
        assert_eq!(lines(&h).into_iter().map(|(_, ink)| ink).collect::<Vec<_>>(), [ink]);
    }
}

#[test]
fn the_limits_of_the_table_are_drawn() {
    let limit = ColumnLimit::new("current", None, Some(6.0)).expect("a limit has an end");
    let limits = Limits { columns: vec![limit], ..Limits::default() };
    let warn = |h: &Harness<'_, PlotView>| Tokens::of(&h.ctx, h.ctx.theme()).colors.warn;
    let h = window(table("ten", ten()).with_limits(limits), Some(single()));
    let up = spot(area(&h, "ten"), 0.0, 6.0).y;
    let is_limit = |shape: &Shape| matches!(shape, Shape::LineSegment { points: [a, _], stroke } if stroke.color == warn(&h) && (a.y - up).abs() < 1.0);
    assert!(shapes(&h).iter().any(is_limit));
}

#[test]
fn rows_let_go_while_they_are_read_get_no_ring() {
    let (mut h, held) = held_window(table("ten", ten()), single());
    pick(&h, "ten", 2..4);
    h.run_steps(3);
    assert!(held.has_held(), "the rows picked are read");
    pick(&h, "ten", 0..0);
    end_reads(&mut h, &held);
    assert!(rings(&h, PICKED).is_empty());
    pick(&h, "ten", 2..4);
    end_reads(&mut h, &held);
    assert_eq!(rings(&h, PICKED).len(), 2);
}

#[test]
fn what_is_picked_while_a_box_is_read_stays_picked() {
    let (mut h, held) = held_window(table("ten", ten()), single());
    let area = area(&h, "ten");
    drag(&mut h, spot(area, 1.5, 7.5), spot(area, 5.5, 0.5), Modifiers::SHIFT);
    assert!(picked(&h, "ten").is_empty(), "the box is not read yet");
    pick(&h, "ten", 8..9);
    end_reads(&mut h, &held);
    assert_eq!(picked(&h, "ten"), [2..6, 8..9]);
}

#[test]
fn a_row_pointed_at_in_a_table_drawn_under_this_one_lights_here() {
    let make = |reader: Reader| {
        let under = table("twice", ten());
        let mut both = PlotView::new(reader.clone(), table("ten", ten()));
        both.set_spec(single());
        both.set_overlays("cold".to_owned(), vec![Overlay { legend: "hot".to_owned(), table: under.clone() }]);
        let mut alone = PlotView::new(reader, under);
        alone.set_spec(single());
        [both, alone]
    };
    let mut h = shown(make, |plots, ui| {
        ui.columns(2, |columns| {
            for (plot, ui) in plots.iter_mut().zip(columns) {
                plot.ui(ui);
            }
        });
    });
    h.run_steps(4);
    let alone = area(&h, "twice");
    hover(&mut h, spot(alone, 6.0, 6.0));
    h.get_by_label("Row 7: supply 6 V, current 6 A");
    h.get_by_label("Hot, row 7: supply 6 V, current 6 A");
    assert_eq!(rings(&h, POINTED).len(), 2);
}

#[test]
fn the_legend_names_the_curves_drawn_while_those_chosen_can_not_be_read() {
    let live = Live::new(MemoryTable::load_sweep(25.0), 24);
    let hot = |legend: &str, name: &str, warm: f64| Overlay {
        legend: legend.to_owned(),
        table: table(name, MemoryTable::load_sweep(warm)),
    };
    let (warm, hottest) = (hot("60 °C", "warm", 60.0), hot("85 °C", "hot", 85.0));
    let over_load = |column: &str| along("load current", vec![curve(column, Side::Left, Drawn::Line)]);
    let mut h = window(live.open("load"), Some(over_load("loss")));
    h.state_mut().set_overlays("25 °C".to_owned(), vec![warm, hottest.clone()]);
    h.run_steps(4);
    assert_eq!(lines(&h).len(), 3);

    live.is_broken.store(true, Ordering::Relaxed);
    h.state_mut().set_overlays("25 °C".to_owned(), vec![hottest]);
    h.run_steps(4);
    assert!(says(&h, "row 3 is gone"));
    assert_eq!(lines(&h).len(), 3, "the older curves stay");
    h.get_by_label("60 °C");

    live.is_broken.store(false, Ordering::Relaxed);
    press(&mut h, "Read again");
    h.run_steps(3);
    assert_eq!(lines(&h).len(), 2);
    assert!(h.query_by_label("60 °C").is_none());

    live.is_broken.store(true, Ordering::Relaxed);
    h.state_mut().set_spec(over_load("efficiency"));
    h.run_steps(4);
    let older = h.get_by_label("85 °C");
    assert!(older.accesskit_node().is_disabled(), "its menu would change a curve that is not drawn");
}

#[test]
fn another_table_takes_the_place_of_the_one_before_once_it_is_read() {
    let falling = |unit: &str| {
        let of = |f: fn(f64) -> f64| (0..10).map(|row| f(f64::from(row))).collect::<Vec<_>>();
        let columns = vec![
            ("supply", unit, Role::Independent, of(|v| v)),
            ("current", "A", Role::Measured, of(|v| 9.0 - v)),
        ];
        table("ten", numbers(columns))
    };
    let mut zoomed = single();
    zoomed.bottom.range = Some(ValueRange { lo: 2.0, hi: 6.0 });
    let (mut h, held) = held_window(table("ten", ten()), zoomed.clone());
    let before = lines(&h);
    assert_eq!(before.len(), 1);
    h.state_mut().set_table(falling("V"));
    h.run_steps(4);
    assert!(held.has_held(), "its rows are read");
    assert_eq!(lines(&h), before, "the points drawn stay until then");
    end_reads(&mut h, &held);
    let after = lines(&h);
    assert_eq!(after.len(), 1);
    assert_ne!(after, before);
    assert_eq!(spec(&h), zoomed, "it is looked at as the one before was");

    h.state_mut().set_table(falling("mV"));
    end_reads(&mut h, &held);
    assert_eq!(spec(&h), single(), "2 to 6 V is not 2 to 6 mV");
}

/// The names lie in the chart where they have room, and behind one button in a narrow tile, whose bar folds too.
#[test]
fn a_plot_with_many_curves_stays_inside_a_narrow_tile() {
    const WIDE: f32 = 260.0;
    let names: Vec<String> = (1..=6).map(|scan| format!("counts of the scan {scan}")).collect();
    let cells = |up: f64| (0..10).map(|row| f64::from(row) + up).collect::<Vec<_>>();
    let mut columns = vec![("supply", "V", Role::Independent, cells(0.0))];
    columns.extend(
        names
            .iter()
            .zip([0.0, 1.0, 2.0, 3.0, 4.0, 5.0])
            .map(|(name, up)| (name.as_str(), "A", Role::Measured, cells(up))),
    );
    let curves = names.iter().map(|name| curve(name, Side::Left, Drawn::Line)).collect();
    let mut h = window(table("scans", numbers(columns)), Some(along("supply", curves)));
    h.run_steps(4);
    let tops: Vec<f32> = names.iter().map(|name| h.get_by_label(name).rect().top()).collect();
    assert!(tops.is_sorted() && tops.first() < tops.last(), "a line for each curve");
    h.set_size(vec2(WIDE, 600.0));
    h.run_steps(4);
    for label in ["6 curves", "Plot of scans", "Fine lines"] {
        let rect = h.get_by_label(label).rect();
        assert!(rect.left() >= 0.0 && rect.right() <= WIDE, "{label} lies at {rect:?}");
    }
    press(&mut h, "6 curves");
    for name in &names {
        let rect = h.get_by_label(name).rect();
        assert!(rect.left() >= 0.0 && rect.right() <= WIDE, "{name} lies at {rect:?}");
    }
    press(&mut h, &names[1]);
    press(&mut h, "Points");
    assert_eq!(spec(&h).curves[1].drawn, Drawn::Points);
}

#[test]
fn the_legend_lies_in_the_chart_where_no_curve_runs_and_stays_there() {
    let two = vec![curve("current", Side::Left, Drawn::Line), curve("bias", Side::Left, Drawn::Line)];
    let mut h = window(table("ten", ten()), Some(along("supply", two)));
    let names = |h: &Harness<'_, PlotView>| {
        // the line under the chart has the same names over their numbers
        ["current", "bias"].map(|name| h.get_by_role_and_label(egui::accesskit::Role::Button, name).rect())
    };
    let (before, chart) = (names(&h), area(&h, "ten"));
    for name in before {
        assert!(chart.contains_rect(name), "{name} in {chart}");
        for (line, _) in lines(&h) {
            assert!(!line.iter().any(|at| name.contains(*at)), "no corner of a curve is under {name}");
        }
    }
    turn(&mut h, chart.center(), vec2(0.0, 120.0), Modifiers::COMMAND);
    assert_eq!(names(&h), before, "a zoom does not move it");
}

#[test]
fn one_curve_needs_no_legend_and_a_free_right_axis_is_offered() {
    let mut h = window(table("ten", ten()), Some(single()));
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "current").is_none());
    let chart = area(&h, "ten");
    let right = h.get_by_label("Right: no curve").rect();
    assert!(!chart.shrink(1.0).intersects(right), "{right} covers no curve");
    press(&mut h, "Right: no curve");
    press(&mut h, "offset (V)");
    assert_eq!(spec(&h).curves.last(), Some(&curve("offset", Side::Right, Drawn::Line)));
}

/// The chart cuts a name that its axis has no room for, and the button over it hides the chart's own tooltip.
#[test]
fn the_tooltip_of_an_axis_has_the_whole_of_a_name_that_is_cut() {
    let long = "output voltage of the amplifier behind the first filter";
    let columns = vec![
        ("supply", "V", Role::Independent, vec![0.0, 1.0]),
        (long, "V", Role::Measured, vec![2.0, 3.0]),
    ];
    let spec = along("supply", vec![curve(long, Side::Left, Drawn::Line)]);
    let mut h = window(table("long", numbers(columns)), Some(spec));
    h.set_size(vec2(300.0, 300.0));
    h.run_steps(4);
    h.get_by_label(&format!("Left: {long} (V)")).hover();
    h.run_steps(8);
    let said = format!("{long} (V)\nOpens its columns");
    assert!(h.query_all_by_label_contains(&said).next().is_some(), "the tooltip has all of it");
}

#[test]
fn the_menu_of_an_axis_opens_by_the_keyboard() {
    let mut h = window(table("ten", ten()), Some(single()));
    h.get_by_label("Across: supply (V)").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    h.get_by_label("Rows in order");
}

/// What is pointed at takes one line in a narrow tile too, so nothing in the tile moves with the pointer.
#[test]
fn the_line_under_a_plot_keeps_its_height_in_a_narrow_tile() {
    let mut h = window(table("sweep", ten()), Some(single()));
    let height = |h: &Harness<'_, PlotView>| h.get_by_label_contains("Point at a curve").rect().height();
    let wide = height(&h);
    h.set_size(vec2(300.0, 600.0));
    h.run_steps(4);
    assert_eq!(height(&h), wide);
}
