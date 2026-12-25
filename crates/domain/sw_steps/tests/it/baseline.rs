//! A made spectrum through the step, from table to table.

use core::ops::ControlFlow;
use eventfull_curve::{BaselineSettings, Curve, remove_baseline};
use eventfull_dataset::{Column, ColumnIndex, Columns, Conditions, HeldTable, Role, RowIndex, TableSource as _, Values};
use eventfull_step_module::value;
use std::cell::Cell;
use sw_data::steps::{GoesIn, RunError, StepError, run};
use sw_steps::{BaselineSettingsOwned, built_in};

const ROWS: u32 = 60_000;

/// A band on a rising floor; the places fall, as some spectrometers write them.
fn spectrum() -> (Vec<f64>, Vec<f64>) {
    let x: Vec<f64> = (0..ROWS).map(|row| 3000.0 - f64::from(row) / 20.0).collect();
    let y = x.iter().map(|x| 200.0 + x / 10.0 + 4000.0 / (1.0 + ((x - 1580.0) / 10.0).powi(2))).collect();
    (x, y)
}

fn table((x, y): &(Vec<f64>, Vec<f64>)) -> HeldTable {
    let shift = Column::number("Shift", "1/cm").role(Role::Independent);
    let columns = Columns::new(vec![shift, Column::number("Counts", "")]).expect("two columns");
    let values = vec![Values::Numbers(x.clone()), Values::Numbers(y.clone())];
    HeldTable::new(columns, Conditions::default(), values).expect("a table")
}

fn goes_in(table: &HeldTable) -> [GoesIn<'_>; 1] {
    let columns = vec![(ColumnIndex::new(0), 0), (ColumnIndex::new(1), 1)];
    [GoesIn { input: 0, name: "Sample".into(), table, columns }]
}

#[test]
fn a_long_baseline_is_the_one_of_the_curve_crate_and_says_how_far_it_is() {
    let spectrum = spectrum();
    let table = table(&spectrum);
    let steps = built_in();
    let info = &steps.steps().steps[0];
    let told = Cell::new(0);
    let made = run(
        &steps,
        info,
        &goes_in(&table),
        vec![value(&BaselineSettingsOwned::default()).expect("it has bytes")],
        &|progress| {
            told.set(told.get() + u32::from(progress.done.is_some_and(|done| done.value > 0)));
            ControlFlow::Continue(())
        },
    )
    .expect("it runs");
    assert!(told.get() > 1, "told {} times", told.get());

    let (mut x, mut y) = spectrum;
    x.reverse();
    y.reverse();
    let settings = BaselineSettings::arpls(1e5).expect("in range");
    let mut whole = remove_baseline(&Curve::new(&x, &y).expect("rising"), &settings).expect("a baseline");
    whole.y.reverse();
    whole.removed.reverse();
    let out = &made.tables[0].table;
    assert_eq!(out.row_count(), table.row_count());
    let page = out.rows(&out.columns().places(), RowIndex::new(0)..RowIndex::new(500)).expect("rows");
    let [(_, first), (_, second)] = page.columns() else {
        panic!("two columns")
    };
    assert_eq!(*first, Values::Numbers(whole.y[..500].to_vec()), "in the order of the table's rows");
    assert_eq!(*second, Values::Numbers(whole.removed[..500].to_vec()));
    assert_eq!(made.findings.notes.len(), 1, "it says whether it settled");
}

#[test]
fn a_step_stopped_midway_makes_nothing() {
    let table = table(&spectrum());
    let steps = built_in();
    let stop = run(
        &steps,
        &steps.steps().steps[0],
        &goes_in(&table),
        vec![value(&BaselineSettingsOwned::default()).expect("it has bytes")],
        &|progress| {
            if progress.done.is_some_and(|done| done.value > 0) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        },
    );
    assert!(matches!(stop, Err(StepError::Run(RunError::Stopped))), "{stop:?}");
}
