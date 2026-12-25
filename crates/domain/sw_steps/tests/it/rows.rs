//! What holds for every step that keeps the rows: an axis that falls, cells that are missing, and rows that are no curve.

use crate::made::{even, goes_in, lorentz, numbers, over, region, run_on, same_bits, table, turned, unfit_reason};
use core::ops::Range;
use core::sync::atomic::{AtomicU64, Ordering};
use eventfull_dataset::{ColumnIndex, Columns, Conditions, DatasetError, HeldTable, Page, RowCount, RowIndex, TableSource, TableState};
use eventfull_step_module::module_api::GroupValueOwned;
use eventfull_step_module::value;
use sw_data::steps::GoesIn;
use sw_steps::{NormaliseSettingsOwned, NormaliseTo, RippleSettingsOwned};

/// Two bands on a slope with noise and one spike.
fn curve() -> (Vec<f64>, Vec<f64>) {
    let x = even(1000.0, 1.0, 400);
    let mut y = over(&x, 0.5, |x| 0.1 * x + lorentz(x, 90.0, 1120.0, 20.0) + lorentz(x, 60.0, 1280.0, 30.0));
    y[200] += 80.0;
    (x, y)
}

/// The steps whose first column takes the place of the values, row by row, each with what it must be given.
fn in_place() -> [(&'static str, Vec<GroupValueOwned>); 5] {
    let ripple = RippleSettingsOwned { shortest: 20.0, longest: 80.0, ..RippleSettingsOwned::default() };
    let area = NormaliseSettingsOwned { to: NormaliseTo::Area, region: region(1080.0, 1160.0) };
    [
        ("spikes", vec![]),
        ("baseline", vec![]),
        ("smooth", vec![]),
        ("ripple", vec![value(&ripple).expect("it has bytes")]),
        ("normalise", vec![value(&area).expect("it has bytes")]),
    ]
}

#[test]
fn an_axis_that_falls_gives_the_same_the_other_way_round() {
    let (x, y) = curve();
    let (rising, falling) = (table(&x, &y), table(&turned(&x), &turned(&y)));
    for (id, given) in in_place() {
        let up = run_on(id, &[goes_in(&rising)], &given).unwrap_or_else(|e| panic!("{id}: {e}"));
        let down = run_on(id, &[goes_in(&falling)], &given).unwrap_or_else(|e| panic!("{id}: {e}"));
        for (column, _) in (0..).zip(&up.tables[0].relations) {
            same_bits(&turned(&numbers(&down, 0, column)), &numbers(&up, 0, column));
        }
        assert_eq!(down.findings, up.findings, "{id}");
    }
}

#[test]
fn a_missing_cell_stays_missing_and_no_other_goes() {
    let (x, mut y) = curve();
    y[50] = f64::NAN;
    let table = table(&x, &y);
    for (id, given) in in_place() {
        let made = run_on(id, &[goes_in(&table)], &given).unwrap_or_else(|e| panic!("{id}: {e}"));
        let missing: Vec<usize> = (0..).zip(numbers(&made, 0, 0)).filter(|(_, y)| y.is_nan()).map(|(row, _)| row).collect();
        assert_eq!(missing, [50], "{id}");
    }
}

#[test]
fn rows_that_are_no_curve_are_named_as_the_table_counts_them() {
    let (x, y) = curve();
    let doubled = {
        let mut x = x.clone();
        x[7] = x[6];
        x
    };
    let placeless = {
        let mut x = x.clone();
        x[7] = f64::NAN;
        x
    };
    let endless = {
        let mut y = y.clone();
        y[7] = f64::INFINITY;
        y
    };
    for (x, y) in [(&doubled, &y), (&placeless, &y), (&x, &endless)] {
        let why = unfit_reason(run_on("spikes", &[goes_in(&table(x, y))], &[]));
        assert!(why.contains("ow 8 "), "{why}");
        // the last eight rows, the other way round: the pair ends one row later
        let why = unfit_reason(run_on("spikes", &[goes_in(&table(&turned(x), &turned(y)))], &[]));
        assert!(why.contains("ow 393 ") || why.contains("ow 394 "), "{why}");
    }
}

/// A table that has a row more each time somebody asks for its length.
struct Growing {
    all: HeldTable,
    has: AtomicU64,
}

impl TableSource for Growing {
    fn columns(&self) -> &Columns {
        self.all.columns()
    }

    fn conditions(&self) -> &Conditions {
        self.all.conditions()
    }

    fn row_count(&self) -> RowCount {
        RowCount::new(self.has.fetch_add(1, Ordering::Relaxed))
    }

    fn rows(&self, columns: &[ColumnIndex], rows: Range<RowIndex>) -> Result<Page, DatasetError> {
        self.all.rows(columns, rows)
    }

    fn state(&self) -> TableState {
        TableState::Growing
    }
}

#[test]
fn a_table_that_grows_meanwhile_goes_in_with_the_rows_it_had() {
    let (x, y) = curve();
    let growing = Growing { all: table(&x, &y), has: AtomicU64::new(300) };
    let sample = GoesIn {
        input: 0,
        name: "Sample".into(),
        table: &growing,
        columns: vec![(ColumnIndex::new(0), 0), (ColumnIndex::new(1), 1)],
    };
    let made = run_on("spikes", &[sample], &[]).expect("it runs");
    let then = run_on("spikes", &[goes_in(&table(&x[..300], &y[..300]))], &[]).expect("it runs");
    same_bits(&numbers(&made, 0, 0), &numbers(&then, 0, 0));
}
