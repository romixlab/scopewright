//! A curve read at other places.

use crate::made::{
    ACROSS, even, goes_in, lorentz, notes, numbers, over, refused_field, run_on, run_with, same_bits, table, turned, unfit_reason,
};
use eventfull_curve::{Between as Reading, Curve, ResampleSettings as Direct, resample};
use eventfull_dataset::{Column, ColumnIndex, Columns, Conditions, HeldTable, Role, Values};
use eventfull_step_module::api::{Relation, Rows};
use eventfull_step_module::tables::ColumnAt;
use sw_data::steps::GoesIn;
use sw_steps::{Between, ResampleSettings};

fn curve() -> (Vec<f64>, Vec<f64>) {
    let x = even(0.0, 1.0, 101);
    let mut y = over(&x, 0.5, |x| lorentz(x, 50.0, 40.0, 12.0));
    y[70] = f64::NAN;
    (x, y)
}

/// A table whose axis is in `unit`, for its places alone.
fn places(x: &[f64], unit: &str) -> HeldTable {
    let columns = Columns::new(vec![Column::number("Shift", unit).role(Role::Independent)]).expect("a column");
    HeldTable::new(columns, Conditions::default(), vec![Values::Numbers(x.to_vec())]).expect("a table")
}

fn second(table: &HeldTable) -> GoesIn<'_> {
    GoesIn {
        input: 1,
        name: "Other".into(),
        table,
        columns: vec![(ColumnIndex::new(0), 0)],
    }
}

#[test]
fn even_places_are_those_of_the_curve_crate() {
    let (x, y) = curve();
    let curve = Curve::new(&x, &y).expect("rising");
    for (between, reading) in [(Between::Straight, Reading::Straight), (Between::Cubic, Reading::Cubic)] {
        let made = run_with("resample", &x, &y, &ResampleSettings { step: 0.4, between }).expect("it runs");
        let direct = resample(&curve, &Direct::every(0.4).expect("a step").between(reading)).expect("read");
        same_bits(&numbers(&made, 0, 0), &direct.x);
        same_bits(&numbers(&made, 0, 1), &direct.y);
        same_bits(&numbers(&made, 1, 0), &direct.removed);
        let at = |column| ColumnAt { table: 0, column };
        assert_eq!(made.tables[0].relations, [Relation::Replaces(at(0)), Relation::Replaces(at(1))]);
        assert_eq!(made.tables[1].relations, [Relation::TakenFrom(at(1))]);
        assert_eq!(made.tables[1].rows, Rows::Of { table: 0 });
        let notes = notes(&made);
        assert!(notes.contains("told: The curve was read at 251 places."), "{notes}");
        assert!(notes.contains("beside a missing cell"), "{notes}");
        assert!(!notes.contains("smooth the curve first"), "{notes}");
    }
}

#[test]
fn the_places_of_another_curve_are_taken_in_its_order() {
    let (x, y) = curve();
    let other = even(-1.0, 2.5, 30);
    let direct = Direct::at(&other).expect("rising");
    let direct = resample(&Curve::new(&x, &y).expect("rising"), &direct).expect("read");
    let (sample, falling) = (table(&x, &y), places(&turned(&other), ACROSS));
    let made = run_on("resample", &[goes_in(&sample), second(&falling)], &[]).expect("it runs");
    same_bits(&numbers(&made, 0, 0), &turned(&direct.x));
    same_bits(&numbers(&made, 0, 1), &turned(&direct.y));
    same_bits(&numbers(&made, 1, 0), &direct.removed);
    let notes = notes(&made);
    assert!(notes.contains("The new places are 2.5 1/cm apart, the old ones 1 1/cm on average."), "{notes}");

    let nanometres = places(&other, "nm");
    let why = unfit_reason(run_on("resample", &[goes_in(&sample), second(&nanometres)], &[]));
    assert!(why.contains("\"nm\""), "{why}");
}

#[test]
fn a_setting_out_of_range_is_named() {
    let (x, y) = curve();
    for (field, step, between) in [
        ("step", 0.0, Between::Straight),
        ("step", -1.0, Between::Straight),
        ("step", f64::INFINITY, Between::Straight),
        // more places than a curve may have
        ("step", 1e-6, Between::Straight),
        ("between", 1.0, Between::Unknown(9)),
    ] {
        assert_eq!(refused_field(run_with("resample", &x, &y, &ResampleSettings { step, between })).0, field, "{step}");
    }
}

#[test]
fn places_that_do_not_rise_are_named_as_their_table_counts_them() {
    let (x, y) = curve();
    let sample = table(&x, &y);
    // the third and the fourth row are the same place
    let doubled = [0.0, 1.0, 2.0, 2.0, 3.0];
    for (x, row) in [(doubled.to_vec(), "row 4 "), (turned(&doubled), "row 3 ")] {
        let why = unfit_reason(run_on("resample", &[goes_in(&sample), second(&places(&x, ACROSS))], &[]));
        assert!(why.contains(row), "{why}");
    }
    let missing = places(&[0.0, 1.0, f64::NAN, 3.0], ACROSS);
    let why = unfit_reason(run_on("resample", &[goes_in(&sample), second(&missing)], &[]));
    assert!(why.starts_with("Row 3 has no place on the axis"), "{why}");
}

#[test]
fn places_beside_the_curve_are_refused() {
    let (x, y) = curve();
    let (sample, beyond) = (table(&x, &y), places(&even(500.0, 1.0, 20), ACROSS));
    let why = unfit_reason(run_on("resample", &[goes_in(&sample), second(&beyond)], &[]));
    assert!(why.starts_with("No place gets a value"), "{why}");
    let empty = vec![f64::NAN; x.len()];
    let why = unfit_reason(run_with("resample", &x, &empty, &ResampleSettings { step: 0.5, between: Between::Straight }));
    assert!(why.starts_with("No place gets a value"), "{why}");
}
