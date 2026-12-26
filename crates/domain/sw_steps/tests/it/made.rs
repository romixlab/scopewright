//! Curves whose answer is known, and a step run on them from table to table.

use core::ops::ControlFlow;
use eventfull_dataset::{Column, ColumnIndex, Columns, Conditions, HeldTable, Role, TableSource as _, Values};
use eventfull_step_module::module_api::GroupValueOwned;
use eventfull_step_module::tables::{DrawnRegionsOwned, JobErrorOwned, NoteLevel, Region};
use eventfull_step_module::{Group, value};
use eventfull_table_testkit::given_settings;
use sw_step_run::{GoesIn, Made, RunError, StepError, run};
use sw_steps::built_in;

/// The unit of the axis of a made curve.
pub const ACROSS: &str = "1/cm";
/// The unit of its values.
pub const VALUES: &str = "V";

/// So many places from `from` on, `step` apart.
pub fn even(from: f64, step: f64, rows: u32) -> Vec<f64> {
    (0..rows).map(|row| from + step * f64::from(row)).collect()
}

/// A Lorentz band of this full width at half its height.
pub fn lorentz(x: f64, height: f64, centre: f64, width: f64) -> f64 {
    let u = (x - centre) / width;
    height / (1.0 + 4.0 * u * u)
}

/// Noise between -1 and 1, the same on every PC.
pub fn noise(rows: usize) -> Vec<f64> {
    let mut state = 11_u64;
    let next = |_| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 40) as f64 / f64::from(1 << 24) * 2.0 - 1.0
    };
    (0..rows).map(next).collect()
}

/// `curve` at each place, with noise of at most `rough`.
pub fn over(x: &[f64], rough: f64, curve: impl Fn(f64) -> f64) -> Vec<f64> {
    x.iter().zip(noise(x.len())).map(|(x, noise)| curve(*x) + rough * noise).collect()
}

/// A band of 600 at 1325 that is 240 wide and one of 440 at 1590 that is 90 wide, on a line, with noise.
pub fn wide_bands() -> (Vec<f64>, Vec<f64>) {
    let x = even(90.0, 0.993, 3435);
    let y = over(&x, 10.0, |x| 200.0 + 0.05 * x + lorentz(x, 600.0, 1325.0, 240.0) + lorentz(x, 440.0, 1590.0, 90.0));
    (x, y)
}

/// The table of a curve, its axis in [ACROSS] and its values in [VALUES].
pub fn table(x: &[f64], y: &[f64]) -> HeldTable {
    let shift = Column::number("Shift", ACROSS).role(Role::Independent);
    let columns = Columns::new(vec![shift, Column::number("Signal", VALUES)]).expect("two columns");
    let cells = vec![Values::Numbers(x.to_vec()), Values::Numbers(y.to_vec())];
    HeldTable::new(columns, Conditions::default(), cells).expect("a table")
}

/// The rows of `values` from the last to the first.
pub fn turned(values: &[f64]) -> Vec<f64> {
    values.iter().rev().copied().collect()
}

/// `table` as the curve that goes into a step.
pub fn goes_in(table: &HeldTable) -> GoesIn<'_> {
    GoesIn {
        input: 0,
        name: "Sample".into(),
        table,
        columns: vec![(ColumnIndex::new(0), 0), (ColumnIndex::new(1), 1)],
    }
}

/// The settings of the step `id`: the defaults, but for those `given`.
pub fn settings(id: &str, given: &[GroupValueOwned]) -> Vec<GroupValueOwned> {
    let steps = built_in();
    let shape = steps.shape().expect("the module describes itself");
    let info = steps.steps().steps.into_iter().find(|info| info.id == id).expect("the step");
    given_settings(&shape, &info.settings, given)
}

/// Runs the step `id` over `tables`, with `given` in the place of the defaults.
pub fn run_on(id: &str, tables: &[GoesIn<'_>], given: &[GroupValueOwned]) -> Result<Made, StepError> {
    let steps = built_in();
    let info = steps.steps().steps.into_iter().find(|info| info.id == id).expect("the step");
    run(&steps, &info, tables, settings(id, given), &|_| ControlFlow::Continue(()))
}

/// Runs the step `id` on one curve with the settings `group`.
pub fn run_with<G: Group>(id: &str, x: &[f64], y: &[f64], group: &G) -> Result<Made, StepError> {
    run_on(id, &[goes_in(&table(x, y))], &[value(group).expect("it has bytes")])
}

/// The numbers of a column that came out.
pub fn numbers(made: &Made, table: usize, column: u32) -> Vec<f64> {
    let cells = made.tables[table].table.cells(ColumnIndex::new(column)).expect("the column");
    cells.numbers().expect("numbers").to_vec()
}

/// The names and units of the columns of a table that came out.
pub fn described(made: &Made, table: usize) -> Vec<(String, String)> {
    let columns = made.tables[table].table.columns();
    columns.iter().map(|column| (column.name.clone(), column.unit.symbol().to_owned())).collect()
}

/// Fails unless both have the same bits.
#[track_caller]
pub fn same_bits(is: &[f64], expected: &[f64]) {
    assert_eq!(is.len(), expected.len(), "the number of rows");
    let off = is.iter().zip(expected).position(|(a, b)| a.to_bits() != b.to_bits());
    assert_eq!(off, None, "the first row that differs");
}

/// Fails unless the two are at most `off` apart.
#[track_caller]
pub fn near(is: f64, expected: f64, off: f64) {
    assert!((is - expected).abs() <= off, "{is} is not within {off} of {expected}");
}

/// The field a step refused, and why.
#[track_caller]
pub fn refused_field(made: Result<Made, StepError>) -> (String, String) {
    match made {
        Err(StepError::Run(RunError::Module(JobErrorOwned::Setting { field, reason, .. }))) => (field, reason),
        other => panic!("no setting was refused: {other:?}"),
    }
}

/// Why a step cannot work on the curve.
#[track_caller]
pub fn unfit_reason(made: Result<Made, StepError>) -> String {
    match made {
        Err(StepError::Run(RunError::Module(JobErrorOwned::Unfit { reason, .. }))) => reason,
        other => panic!("the curve was not refused: {other:?}"),
    }
}

/// The notes of a result with their level, a line each.
pub fn notes(made: &Made) -> String {
    let level = |level: &NoteLevel| match level {
        NoteLevel::Told => "told",
        NoteLevel::Doubtful => "doubtful",
        NoteLevel::Failed => "failed",
        NoteLevel::Unknown(_) => "unknown",
    };
    let notes = made.findings.notes.iter().map(|note| format!("{}: {}\n", level(&note.level), note.text));
    notes.collect()
}

/// The figure of this name.
#[track_caller]
pub fn figure(made: &Made, name: &str) -> (f64, Option<f64>, String) {
    let figure = made.findings.figures.iter().find(|figure| figure.name == name);
    let figure = figure.unwrap_or_else(|| panic!("no figure {name}: {:?}", made.findings.figures));
    (figure.number.value, figure.number.error, figure.unit.clone())
}

/// One region drawn on the axis of a made curve.
pub fn region(from: f64, to: f64) -> DrawnRegionsOwned {
    DrawnRegionsOwned { unit: ACROSS.into(), regions: vec![Region { from, to }] }
}
