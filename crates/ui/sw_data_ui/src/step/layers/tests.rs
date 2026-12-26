//! How what a step made is laid beside what went in.

use super::*;
use eventfull_dataset::{Columns, Conditions, HeldTable, Page, RowCount, Values};
use eventfull_step_api::{FindingsOwned, InputInfoOwned, KindNeeded, NeedOwned};
use eventfull_table_api::{BandOwned, ColumnAt, MarkAt, MarkOwned, Measure, Region};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use ww_api::prelude::MaxLen;

const ACROSS: ColumnAt = ColumnAt { table: 0, column: 0 };
const VALUES: ColumnAt = ColumnAt { table: 0, column: 1 };

fn need(role: RoleNeeded) -> NeedOwned {
    NeedOwned {
        label: "Need".into(),
        kind: KindNeeded::Number,
        role,
        columns_min: 1,
        columns_max: 1,
    }
}

fn info() -> StepInfoOwned {
    StepInfoOwned {
        id: "made".into(),
        label: "Made".into(),
        about: "A step.".into(),
        menu: String::new(),
        settings: Vec::new(),
        inputs: vec![InputInfoOwned {
            label: "Curve".into(),
            tables_min: 1,
            tables_max: 1,
            needs: vec![need(RoleNeeded::Independent), need(RoleNeeded::Measured)],
        }],
        drawn: Vec::new(),
    }
}

fn given() -> Vec<Given> {
    let columns = [(0, 0), (1, 1)].map(|(column, need)| (ColumnIndex::new(column), need));
    vec![Given { input: 0, columns: columns.to_vec() }]
}

fn held(columns: Vec<(Column, Vec<f64>)>) -> HeldTable {
    let (columns, cells): (Vec<_>, Vec<_>) = columns.into_iter().map(|(column, cells)| (column, Values::Numbers(cells))).unzip();
    HeldTable::new(Columns::new(columns).expect("columns"), Conditions::default(), cells).expect("cells that fit")
}

/// Four rows at 1, 2, 3 and 4 of 10, 20, 40 and 30 counts.
fn table() -> OpenTable {
    let shift = Column::number("shift", "1/cm").role(Role::Independent);
    let source = held(vec![
        (shift, vec![1.0, 2.0, 3.0, 4.0]),
        (Column::number("counts", "V"), vec![10.0, 20.0, 40.0, 30.0]),
    ]);
    let path = MaxLen::new("data/curve".to_owned()).expect("a short path");
    let at = DataRefOwned { place: DataPlaceOwned::Project, path: DataPathOwned(path) };
    OpenTable::new(at, Arc::new(source))
}

fn made(rows: Rows, columns: Vec<(Column, Vec<f64>, Relation)>) -> Made {
    let relations = columns.iter().map(|(_, _, relation)| *relation).collect();
    let table = held(columns.into_iter().map(|(column, cells, _)| (column, cells)).collect());
    let tables = vec![MadeTable { name: "Made".into(), rows, table, relations }];
    Made { tables, findings: FindingsOwned::default() }
}

fn layers(made: &Made) -> Layers {
    laid(&table(), &info(), &given(), made).expect("a table in memory reads")
}

fn names(layers: &Layers) -> Vec<&str> {
    layers.all.iter().map(|layer| layer.column.as_str()).collect()
}

/// The cells of the column `name`, written as text so that a missing one equals another.
fn cells(layers: &Layers, name: &str) -> String {
    let source = &*layers.table.source;
    format!(
        "{:?}",
        numbers(source, source.columns().find(name).expect("the layer is there"), source.all_rows()).expect("it reads")
    )
}

fn counts(name: &str) -> Column {
    Column::number(name, "V")
}

#[test]
fn each_relation_is_a_layer_and_the_rest_is_what_none_explains() {
    let made = made(
        Rows::Of { table: 0 },
        vec![
            (counts("counts"), vec![8.0, 18.0, 35.0, 28.0], Relation::Replaces(VALUES)),
            (counts("base"), vec![2.0, 2.0, 2.0, 2.0], Relation::TakenFrom(VALUES)),
        ],
    );
    let layers = layers(&made);
    assert_eq!(names(&layers), ["counts", "Result: counts", "Taken away: base", "Rest: counts"]);
    assert_eq!(cells(&layers, "Rest: counts"), "[0.0, 0.0, 3.0, 0.0]");
    assert_eq!(layers.table.at, table().at, "its rows are those of the table");
    let spec = layers.spec(None);
    assert_eq!(spec.across, Across::Column("shift".into()));
    assert_eq!(spec.curves.len(), 4);
    assert!(spec.check(layers.table.source.columns()).is_ok(), "the plot can draw it");
}

#[test]
fn no_rest_is_shown_where_nothing_is_left_or_the_step_gives_it() {
    let whole = made(
        Rows::Of { table: 0 },
        vec![
            (counts("counts"), vec![8.0, 18.0, 38.0, 28.0], Relation::Replaces(VALUES)),
            (counts("base"), vec![2.0; 4], Relation::TakenFrom(VALUES)),
        ],
    );
    assert_eq!(names(&layers(&whole)), ["counts", "Result: counts", "Taken away: base"]);
    let fit = made(
        Rows::Of { table: 0 },
        vec![
            (counts("fit"), vec![9.0, 21.0, 40.0, 30.0], Relation::Over(VALUES)),
            (counts("rest"), vec![1.0, -1.0, 0.0, 0.0], Relation::New),
        ],
    );
    assert_eq!(names(&layers(&fit)), ["counts", "Over it: fit", "New: rest"]);
    let scaled = made(
        Rows::Of { table: 0 },
        vec![(Column::number("counts", ""), vec![0.25, 0.5, 1.0, 0.75], Relation::Replaces(VALUES))],
    );
    let scaled = layers(&scaled);
    assert_eq!(names(&scaled), ["counts", "Result: counts"], "another unit has no difference");
    assert_eq!(scaled.spec(None).curves.last().map(|curve| curve.side), Some(Side::Right));
}

#[test]
fn a_table_with_rows_of_its_own_lies_along_the_same_axis() {
    let made = made(
        Rows::Own { rows: None },
        vec![
            (Column::number("shift", "1/cm").role(Role::Independent), vec![1.5, 2.5], Relation::Replaces(ACROSS)),
            (counts("counts"), vec![15.0, 30.0], Relation::Replaces(VALUES)),
        ],
    );
    let layers = layers(&made);
    assert_eq!(names(&layers), ["counts", "Result: counts"]);
    assert_eq!(cells(&layers, "shift"), "[1.0, 2.0, 3.0, 4.0, 1.5, 2.5]");
    assert_eq!(cells(&layers, "Result: counts"), "[NaN, NaN, NaN, NaN, 15.0, 30.0]");
    assert_ne!(layers.table.at, table().at, "a row of the step is none of the table");
}

/// A table that has a row more after each read.
struct Grows {
    held: HeldTable,
    rows: AtomicU64,
}

impl TableSource for Grows {
    fn columns(&self) -> &Columns {
        self.held.columns()
    }

    fn conditions(&self) -> &Conditions {
        self.held.conditions()
    }

    fn row_count(&self) -> RowCount {
        RowCount::new(self.rows.load(Ordering::SeqCst))
    }

    fn rows(&self, columns: &[ColumnIndex], rows: Range<RowIndex>) -> Result<Page, DatasetError> {
        self.rows.fetch_add(1, Ordering::SeqCst);
        self.held.rows(columns, rows)
    }
}

#[test]
fn rows_that_come_while_the_input_is_read_move_nothing() {
    let shift = || Column::number("shift", "1/cm").role(Role::Independent);
    let places: Vec<f64> = (1..=8).map(f64::from).collect();
    let held = held(vec![(shift(), places.clone()), (counts("counts"), places)]);
    let source = Grows { held, rows: AtomicU64::new(4) };
    let grows = OpenTable::new(table().at, Arc::new(source));
    let made = made(
        Rows::Own { rows: None },
        vec![
            (shift(), vec![1.5, 2.5], Relation::Replaces(ACROSS)),
            (counts("counts"), vec![15.0, 30.0], Relation::Replaces(VALUES)),
        ],
    );
    let layers = laid(&grows, &info(), &given(), &made).expect("a table in memory reads");
    assert_eq!(cells(&layers, "shift"), "[1.0, 2.0, 3.0, 4.0, 1.5, 2.5]");
    assert_eq!(cells(&layers, "Result: counts"), "[NaN, NaN, NaN, NaN, 15.0, 30.0]");
}

#[test]
fn a_table_along_another_axis_is_told_apart() {
    let made = made(
        Rows::Own { rows: None },
        vec![
            (Column::number("lag", "s").role(Role::Independent), vec![1.0], Relation::New),
            (counts("power"), vec![2.0], Relation::New),
        ],
    );
    let layers = layers(&made);
    assert_eq!(names(&layers), ["counts"]);
    assert_eq!(layers.apart, ["Made"]);
}

#[test]
fn bands_and_marks_lie_on_the_curve() {
    let measure = |value| Measure { value, error: None };
    let mut made = Made { tables: Vec::new(), findings: FindingsOwned::default() };
    made.findings.bands = vec![BandOwned {
        across: ACROSS,
        of: VALUES,
        name: "G".into(),
        place: measure(3.0),
        width: measure(1.0),
        height: measure(20.0),
        area: measure(20.0),
    }];
    let mark = |at| MarkOwned { across: ACROSS, name: "Spike".into(), at };
    made.findings.marks = vec![mark(MarkAt::Point(1.5)), mark(MarkAt::Region(Region { from: 1.9, to: 3.0 }))];
    let layers = layers(&made);
    assert_eq!(names(&layers), ["counts", "Bands: counts", "Marks: counts"]);
    let bands = cells(&layers, "Bands: counts");
    assert!(bands.contains("20.0, 40.0, NaN, 30.0, 30.0"), "{bands}");
    let marks = cells(&layers, "Marks: counts");
    assert!(marks.starts_with("[NaN, 20.0, 40.0, NaN"), "the rows inside the stretch: {marks}");
    assert!(marks.contains("15.0, 19.0, 40.0]"), "the place and both ends: {marks}");
}

#[test]
fn what_a_person_hid_stays_hidden_in_the_next_result() {
    let made = made(
        Rows::Of { table: 0 },
        vec![
            (counts("counts"), vec![8.0, 18.0, 35.0, 28.0], Relation::Replaces(VALUES)),
            (counts("base"), vec![2.0; 4], Relation::TakenFrom(VALUES)),
        ],
    );
    let before = layers(&made);
    let mut spec = before.spec(None);
    before.toggle(&mut spec, &before.all[2]);
    assert_eq!(spec.curves.len(), 3);
    let after = layers(&made).spec(Some((&before, &spec)));
    assert_eq!(after, spec);
    before.toggle(&mut spec, &before.all[2]);
    assert_eq!(spec.curves.len(), 4);
}

#[test]
fn the_last_curve_can_not_be_hidden() {
    let input = Layers::of_input(&table(), &info(), &given());
    let spec = input.spec(None);
    assert!(input.refusal(&spec, &input.all[0]).is_some_and(|why| why.contains("needs one curve")));
}

#[test]
fn an_error_column_follows_the_column_it_is_of() {
    let made = made(
        Rows::Of { table: 0 },
        vec![
            (counts("off by").role(Role::ErrorOf("smooth".into())), vec![1.0; 4], Relation::New),
            (counts("smooth"), vec![10.0, 20.0, 40.0, 30.0], Relation::Replaces(VALUES)),
        ],
    );
    let layers = layers(&made);
    assert_eq!(names(&layers), ["counts", "Result: smooth"]);
    let columns = layers.table.source.columns();
    assert!(columns.error_of("Result: smooth").is_some(), "the plot draws it as an error");
}
