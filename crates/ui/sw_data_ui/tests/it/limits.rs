//! Limits on the page: lines, arrows and masks over a laid out plot, and the words of a checked table.

use crate::tiles::{shown, table};
use egui::{Pos2, Rect, Shape, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_dataset::{Cell, Column, Columns, Conditions, DatasetError, MemoryTable, Page, Role, RowCount, RowIndex};
use eventfull_dataset::{ColumnIndex, TableSource};
use eventfull_dataset_view::{
    Across, AxisLook, ColumnLimit, CurveSpec, Drawn, Limits, Mask, Plot, PlotData, PlotSpec, Scale, Side, Size, Table,
    ValueRange,
};
use std::ops::Range;
use std::sync::{Arc, Mutex};
use sw_data_ui::{Checked, OpenTable, Reader, limit_lines};
use sw_session_host::{HeldTasks, Tasks};
use ve_basics::calls::im_promise::{Manual, Runtime, Settings, Wake};

/// Where the plot of these tests stands: 800 by 400 points from (50, 50).
fn area() -> Rect {
    Rect::from_min_size(pos2(50.0, 50.0), vec2(800.0, 400.0))
}

/// A finished table of number columns `(name, unit)`, the first one set, with `rows`.
fn numbers(columns: &[(&str, &str)], rows: &[&[f64]]) -> MemoryTable {
    let columns = columns.iter().enumerate().map(|(at, (name, unit))| {
        let column = Column::number(name, unit);
        if at == 0 { column.role(Role::Independent) } else { column }
    });
    let mut table = MemoryTable::growing(Columns::new(columns.collect()).expect("columns")).expect("a table");
    for row in rows {
        let cells: Vec<_> = row.iter().map(|v| if v.is_nan() { Cell::Missing } else { Cell::Number(*v) }).collect();
        table.push(&cells).expect("a row");
    }
    table
}

/// `frequency` 0 to 100 Hz with `gain` in dB, `phase` in ° and `noise` in dB that is on no axis.
fn sweep() -> MemoryTable {
    numbers(
        &[("frequency", "Hz"), ("gain", "dB"), ("phase", "°"), ("noise", "dB")],
        &[&[0.0, 2.0, 0.0, 1.0], &[50.0, 5.0, 40.0, 1.0], &[100.0, 8.0, 90.0, 1.0]],
    )
}

fn curve(column: &str, side: Side) -> CurveSpec {
    CurveSpec { column: column.to_owned(), side, drawn: Drawn::Line }
}

fn look(scale: Scale, lo: f64, hi: f64) -> AxisLook {
    AxisLook { scale, range: Some(ValueRange { lo, hi }) }
}

/// Gain at the left from 0 to 10 dB and phase at the right from 0 to 100°, against 0 to 100 Hz.
fn spec() -> PlotSpec {
    PlotSpec {
        across: Across::Column("frequency".to_owned()),
        curves: vec![curve("gain", Side::Left), curve("phase", Side::Right)],
        bottom: look(Scale::Linear, 0.0, 100.0),
        left: look(Scale::Linear, 0.0, 10.0),
        right: look(Scale::Linear, 0.0, 100.0),
        overlay: Vec::new(),
    }
}

fn column(name: &str, lower: Option<f64>, upper: Option<f64>) -> Limits {
    Limits {
        columns: vec![ColumnLimit::new(name, lower, upper).expect("a limit")],
        masks: Vec::new(),
    }
}

/// What one frame drew: the texts with where they stand, and the straight pieces.
#[derive(Debug, Default)]
struct Drawing {
    texts: Vec<(String, Pos2)>,
    lines: Vec<[Pos2; 2]>,
}

impl Drawing {
    fn add(&mut self, shape: &Shape) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| self.add(shape)),
            Shape::Text(text) => self.texts.push((text.galley.text().to_owned(), text.pos)),
            Shape::LineSegment { points, .. } => self.lines.push(*points),
            Shape::Path(path) => self.lines.extend(path.points.windows(2).map(|two| [two[0], two[1]])),
            _ => {}
        }
    }

    fn text(&self, text: &str) -> Pos2 {
        let found = self.texts.iter().find(|(written, _)| written == text);
        found.unwrap_or_else(|| panic!("no `{text}` in {:?}", self.texts)).1
    }

    /// The pieces that lie flat at `y`.
    fn flat_at(&self, y: f32) -> usize {
        self.lines.iter().filter(|[a, b]| (a.y - y).abs() < 0.5 && (b.y - y).abs() < 0.5).count()
    }
}

/// What [limit_lines] draws for `limits` over the plot of `spec` of `source`, its columns told as `columns`.
fn drawn_as(source: &MemoryTable, spec: &PlotSpec, limits: Limits, columns: Columns) -> Drawing {
    let tables = [Table { name: "sweep", source }];
    let data = PlotData::read(&tables, spec, 800).expect("reads");
    let size = Size { width: 800.0, height: 400.0 };
    let plot = Plot::layout(&data, spec, size).expect("lays out");
    let h: Harness<'_, (Plot, Columns, Limits)> = shown(
        move |_| (plot, columns, limits),
        |(plot, columns, limits), ui| limit_lines(ui.painter(), area(), plot, columns, limits),
    );
    let mut drawing = Drawing::default();
    h.output().shapes.iter().for_each(|clipped| drawing.add(&clipped.shape));
    drawing
}

fn drawn(spec: &PlotSpec, limits: Limits) -> Drawing {
    let source = sweep();
    let columns = source.columns().clone();
    drawn_as(&source, spec, limits, columns)
}

/// The height on the screen of `value` on an axis from 0 to `top`.
fn height(value: f32, top: f32) -> f32 {
    area().bottom() - value / top * area().height()
}

#[test]
fn a_limit_is_drawn_on_the_side_its_curve_stands_on() {
    let left = drawn(&spec(), column("gain", None, Some(6.0)));
    assert_eq!(left.flat_at(height(6.0, 10.0)), 1);
    assert!(left.text("max 6 dB").x < area().center().x);
    let right = drawn(&spec(), column("phase", None, Some(45.0)));
    assert_eq!(right.flat_at(height(45.0, 100.0)), 1);
    assert!(right.text("max 45 °").x > area().center().x);
}

#[test]
fn a_column_on_no_axis_draws_nothing() {
    let drawing = drawn(&spec(), column("noise", Some(0.5), Some(6.0)));
    assert!(drawing.lines.is_empty() && drawing.texts.is_empty(), "{drawing:?}");
}

#[test]
fn lower_and_upper_differ_in_their_dashes_and_their_words() {
    let drawing = drawn(&spec(), column("gain", Some(4.0), Some(6.0)));
    assert_eq!(drawing.flat_at(height(6.0, 10.0)), 1, "solid");
    assert!(drawing.flat_at(height(4.0, 10.0)) > 20, "dashed: {:?}", drawing.lines.len());
    drawing.text("min 4 dB");
    drawing.text("max 6 dB");
}

#[test]
fn a_log_axis_places_a_limit_and_has_no_place_for_one_at_or_below_0() {
    let mut log = spec();
    log.left = look(Scale::Log, 1.0, 100.0);
    let drawing = drawn(&log, column("gain", None, Some(10.0)));
    assert_eq!(drawing.flat_at(area().center().y), 1, "a decade of two is half way");
    for lower in [0.0, -3.0] {
        let drawing = drawn(&log, column("gain", Some(lower), None));
        assert!(drawing.lines.is_empty() && drawing.texts.is_empty(), "{lower}: {drawing:?}");
    }
}

#[test]
fn a_limit_outside_the_range_shown_is_an_arrow_at_that_edge() {
    let drawing = drawn(&spec(), column("gain", Some(-5.0), Some(20.0)));
    assert!(drawing.text("max 20 dB").y < area().center().y);
    assert!(drawing.text("min -5 dB").y > area().center().y);
    assert_eq!(drawing.flat_at(area().top()) + drawing.flat_at(area().bottom()), 0, "no line along an edge");
    let long = drawing.lines.iter().filter(|[a, b]| (a.x - b.x).abs() > 100.0).count();
    assert_eq!(long, 0, "no line across the plot: {:?}", drawing.lines);
    assert!(!drawing.lines.is_empty(), "the arrows");
}

#[test]
fn a_limit_is_converted_into_the_unit_of_its_axis_and_labelled_in_its_own() {
    let source = numbers(&[("t", "s"), ("a", "V"), ("b", "mV")], &[&[0.0, 0.2, 100.0], &[1.0, 0.4, 300.0]]);
    let spec = PlotSpec {
        across: Across::Column("t".to_owned()),
        curves: vec![curve("a", Side::Left), curve("b", Side::Left)],
        left: look(Scale::Linear, 0.0, 1.0),
        ..PlotSpec::default()
    };
    let columns = source.columns().clone();
    let drawing = drawn_as(&source, &spec, column("b", None, Some(500.0)), columns);
    assert_eq!(drawing.flat_at(area().center().y), 1, "500 mV on an axis up to 1 V");
    drawing.text("b max 500 mV");
    let other = numbers(&[("t", "s"), ("a", "V"), ("b", "A")], &[]).columns().clone();
    let drawing = drawn_as(&source, &spec, column("b", None, Some(0.5)), other);
    assert!(drawing.lines.is_empty(), "amperes don't stand on volts: {drawing:?}");
}

#[test]
fn a_mask_is_drawn_as_its_edges_over_its_across_column_alone() {
    let mask = |across: &str| Limits {
        columns: Vec::new(),
        masks: vec![Mask::new(across, "gain", Vec::new(), vec![(10.0, 5.0), (100.0, 8.0)]).expect("a mask")],
    };
    let drawing = drawn(&spec(), mask("frequency"));
    let ends = [pos2(130.0, height(5.0, 10.0)), pos2(area().right(), height(8.0, 10.0))];
    let near = |a: Pos2, b: Pos2| a.distance(b) < 0.5;
    assert!(drawing.lines.iter().any(|[a, b]| near(*a, ends[0]) && near(*b, ends[1])), "{:?}", drawing.lines);
    drawing.text("mask max");
    let drawing = drawn(&spec(), mask("phase"));
    assert!(drawing.lines.is_empty() && drawing.texts.is_empty(), "{drawing:?}");
}

fn upper_mask(points: Vec<(f64, f64)>) -> Limits {
    let mask = Mask::new("frequency", "gain", Vec::new(), points).expect("a mask");
    Limits { columns: Vec::new(), masks: vec![mask] }
}

#[test]
fn a_mask_is_straight_in_values_on_a_log_axis_and_starts_where_the_axis_does() {
    let mut log = spec();
    log.bottom = look(Scale::Log, 1.0, 100.0);
    let drawing = drawn(&log, upper_mask(vec![(0.0, 0.0), (100.0, 10.0)]));
    let middle = area().center().x;
    let near = drawing.lines.iter().flatten().find(|point| (point.x - middle).abs() < 4.0);
    let at = near.unwrap_or_else(|| panic!("no point near 10 Hz: {:?}", drawing.lines));
    // at 10 Hz the mask allows 1 dB, and a straight line on the screen would stand near 5 dB
    assert!((at.y - height(1.0, 10.0)).abs() < 3.0, "{at:?}");
}

#[test]
fn a_lower_mask_of_many_close_points_is_dashed() {
    let points: Vec<_> = (0..=1_000).map(|at| (f64::from(at) / 10.0, 4.0)).collect();
    let mask = Mask::new("frequency", "gain", points, Vec::new()).expect("a mask");
    let drawing = drawn(&spec(), Limits { columns: Vec::new(), masks: vec![mask] });
    let y = height(4.0, 10.0);
    let at_y = drawing.lines.iter().filter(|[a, _]| (a.y - y).abs() < 0.5);
    let covered: f32 = at_y.map(|[a, b]| (b.x - a.x).abs()).sum();
    assert!(covered > 300.0 && covered < 650.0, "dashes and gaps over 800 points: {covered}");
}

#[test]
fn a_column_whose_name_holds_a_comma_is_found_on_its_axis() {
    let source = numbers(&[("t", "s"), ("Vout, load", "V"), ("load", "V")], &[&[0.0, 1.0, 1.0], &[1.0, 2.0, 2.0]]);
    let spec = PlotSpec {
        across: Across::Column("t".to_owned()),
        curves: vec![curve("Vout, load", Side::Left)],
        left: look(Scale::Linear, 0.0, 4.0),
        ..PlotSpec::default()
    };
    let columns = source.columns().clone();
    let drawing = drawn_as(&source, &spec, column("Vout, load", None, Some(2.0)), columns.clone());
    drawing.text("max 2 V");
    let drawing = drawn_as(&source, &spec, column("load", None, Some(2.0)), columns);
    assert!(drawing.lines.is_empty(), "`load` is on no axis: {drawing:?}");
}

#[test]
fn a_plot_says_that_it_draws_the_first_limits_alone() {
    let many = (0..65).map(|_| ColumnLimit::new("gain", None, Some(6.0)).expect("a limit")).collect();
    let drawing = drawn(&spec(), Limits { columns: many, masks: Vec::new() });
    drawing.text("only the first 64 limits are drawn");
}

#[test]
fn rows_outside_different_sides_each_say_their_own() {
    let h = checked(table("g", gains(&[7.0, 0.0, 3.0])).with_limits(column("gain", Some(1.0), Some(6.0))));
    h.get_by_label("row 0: gain above 6 dB");
    h.get_by_label("row 1: gain below 1 dB");
    h.get_by_label("row 2: -");
}

/// A table that grows while it is open.
struct Grows {
    columns: Columns,
    conditions: Conditions,
    table: Mutex<MemoryTable>,
}

impl Grows {
    fn new(table: MemoryTable) -> Arc<Self> {
        let columns = table.columns().clone();
        Arc::new(Self {
            columns,
            conditions: Conditions::default(),
            table: Mutex::new(table),
        })
    }

    fn push(&self, gain: f64) {
        self.table.lock().expect("not poisoned").push(&[Cell::Number(gain)]).expect("a row");
    }
}

impl TableSource for Grows {
    fn columns(&self) -> &Columns {
        &self.columns
    }

    fn conditions(&self) -> &Conditions {
        &self.conditions
    }

    fn row_count(&self) -> RowCount {
        self.table.lock().expect("not poisoned").row_count()
    }

    fn rows(&self, columns: &[ColumnIndex], rows: Range<RowIndex>) -> Result<Page, DatasetError> {
        self.table.lock().expect("not poisoned").rows(columns, rows)
    }
}

/// `source` open with `limits`, shown as its words and the reason of each of its first three rows.
fn checked(source: OpenTable) -> Harness<'static, Checked> {
    let mut h = shown(
        |reader| Checked::new(reader, source),
        |checked, ui| {
            checked.poll();
            ui.label(checked.words().unwrap_or_else(|| "no words".to_owned()));
            for row in 0..3 {
                let why = checked.why_outside(RowIndex::new(row));
                ui.label(format!("row {row}: {}", why.as_deref().unwrap_or("-")));
            }
        },
    );
    h.run_steps(2);
    h
}

fn gains(values: &[f64]) -> MemoryTable {
    let rows: Vec<[f64; 1]> = values.iter().map(|v| [*v]).collect();
    let rows: Vec<&[f64]> = rows.iter().map(<[f64; 1]>::as_slice).collect();
    numbers(&[("gain", "dB")], &rows)
}

#[test]
fn the_words_count_the_rows_outside_and_each_says_why() {
    let limits = column("efficiency", Some(95.0), None);
    let h = checked(table("load", MemoryTable::load_sweep(25.0)).with_limits(limits));
    h.get_by_label("2 of 24 outside");
    h.get_by_label("row 0: efficiency below 95 %");
    h.get_by_label("row 1: efficiency below 95 %");
    h.get_by_label("row 2: -");
}

#[test]
fn a_table_with_none_outside_says_all_inside() {
    let h = checked(table("load", MemoryTable::load_sweep(25.0)).with_limits(column("efficiency", None, Some(100.0))));
    h.get_by_label("all 24 inside");
    h.get_by_label("row 0: -");
}

#[test]
fn an_equal_value_is_inside_and_a_missing_cell_is_neither() {
    let limits = column("gain", Some(1.0), Some(6.0));
    let h = checked(table("g", gains(&[6.0, f64::NAN, 1.0])).with_limits(limits.clone()));
    h.get_by_label("2 of 3 inside, 1 not checked");
    h.get_by_label("row 0: -");
    h.get_by_label("row 1: -");
    let h = checked(table("g", gains(&[7.0, f64::NAN, 1.0])).with_limits(limits));
    h.get_by_label("1 of 3 outside, 1 not checked");
    h.get_by_label("row 0: gain above 6 dB");
    h.get_by_label("row 1: -");
}

#[test]
fn a_row_outside_a_mask_says_which_side() {
    let source = numbers(&[("frequency", "Hz"), ("gain", "dB")], &[&[10.0, 9.0], &[20.0, 1.0], &[30.0, 4.0]]);
    let mask = Mask::new("frequency", "gain", vec![(0.0, 3.0), (100.0, 3.0)], vec![(0.0, 6.0), (100.0, 6.0)]);
    let limits = Limits { columns: Vec::new(), masks: vec![mask.expect("a mask")] };
    let h = checked(table("g", source).with_limits(limits));
    h.get_by_label("2 of 3 outside");
    h.get_by_label("row 0: gain above the mask");
    h.get_by_label("row 1: gain below the mask");
    h.get_by_label("row 2: -");
}

#[test]
fn a_check_that_fails_is_said_in_the_words() {
    let h = checked(table("g", gains(&[1.0])).with_limits(column("nope", None, Some(1.0))));
    assert!(h.query_by_label_contains("limits not checked: ").is_some());
    assert!(h.query_by_label_contains("nope").is_some());
    h.get_by_label("row 0: -");
}

/// Reads held until the test lets one run.
struct Held {
    manual: Manual,
    tasks: Arc<HeldTasks>,
    reader: Reader,
}

impl Held {
    fn new() -> Self {
        let tasks = Arc::new(HeldTasks::new("sw-data-read", Arc::new(sw_session_host::Threads)));
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let reader = Reader::new(runtime, Arc::clone(&tasks) as Arc<dyn Tasks>);
        Self { manual, tasks, reader }
    }

    fn end_one(&self) {
        self.manual.settle();
        futures_lite::future::block_on(self.tasks.take().expect("a read runs"));
        self.manual.settle();
    }
}

#[test]
fn a_growing_table_is_checked_again_one_check_at_a_time_and_older_words_stay() {
    let held = Held::new();
    let source = Grows::new(gains(&[1.0, 7.0]));
    let open = OpenTable::new(crate::tiles::at("data/g"), source.clone());
    let mut checked = Checked::new(held.reader.clone(), open.with_limits(column("gain", None, Some(6.0))));
    checked.poll();
    assert_eq!(checked.words(), None);
    held.end_one();
    checked.poll();
    assert_eq!(checked.words().as_deref(), Some("1 of 2 outside"));
    checked.poll();
    held.manual.settle();
    assert!(!held.tasks.has_held(), "nothing new, nothing read");

    source.push(8.0);
    checked.poll();
    source.push(9.0);
    checked.poll();
    assert_eq!(checked.words().as_deref(), Some("1 of 2 outside"));
    held.end_one();
    assert!(!held.tasks.has_held(), "one check at a time");
    checked.poll();
    assert_eq!(checked.words().as_deref(), Some("3 of 4 outside"));
    assert_eq!(checked.why_outside(RowIndex::new(3)).as_deref(), Some("gain above 6 dB"));
}

#[test]
fn a_table_without_limits_is_never_read() {
    let held = Held::new();
    let mut checked = Checked::new(held.reader.clone(), table("g", gains(&[1.0])));
    checked.poll();
    held.manual.settle();
    assert!(!held.tasks.has_held());
    assert_eq!(checked.words(), None);
}
