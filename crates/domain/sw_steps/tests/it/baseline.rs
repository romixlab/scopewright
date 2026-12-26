//! A baseline taken away, from table to table.

use crate::made::{
    even, goes_in, lorentz, near, notes, numbers, over, refused_field, region, run_with, same_bits, settings, table, turned, wide_bands,
};
use core::f64::consts::TAU;
use core::ops::ControlFlow;
use eventfull_curve::{BaselineSettings, Curve, Region, remove_baseline};
use eventfull_step_module::api::Relation;
use eventfull_step_module::tables::{ColumnAt, DrawnRegionsOwned};
use exact_units::Fixed;
use std::cell::Cell;
use sw_step_run::{RunError, StepError, run};
use sw_steps::{BaselineMethod, BaselineSettingsOwned, built_in};

const SIGNAL: ColumnAt = ColumnAt { table: 0, column: 1 };
/// Rows that take the search many turns.
const ROWS: u32 = 60_000;

/// The stiffness of a baseline that bends over so many rows.
fn stiffness(rows: f64) -> f64 {
    let square = (rows / TAU) * (rows / TAU);
    square * square
}

/// A band on a rising floor; the places fall, as some spectrometers write them.
fn long() -> (Vec<f64>, Vec<f64>) {
    let x = even(3000.0, -0.05, ROWS);
    let y = x.iter().map(|x| 200.0 + x / 10.0 + lorentz(*x, 4000.0, 1580.0, 20.0)).collect();
    (x, y)
}

/// A band 20 wide at 200 on a line, with a little noise.
fn short() -> (Vec<f64>, Vec<f64>) {
    let x = even(0.0, 1.0, 500);
    let y = over(&x, 0.5, |x| 100.0 + 0.2 * x + lorentz(x, 300.0, 200.0, 20.0));
    (x, y)
}

#[test]
fn a_long_baseline_is_the_one_of_the_curve_crate_and_says_how_far_it_is() {
    let (x, y) = long();
    let table = table(&x, &y);
    let steps = built_in();
    let info = steps.steps().steps.into_iter().find(|info| info.id == "baseline").expect("the step");
    let told = Cell::new(0);
    let made = run(&steps, &info, &[goes_in(&table)], settings("baseline", &[]), &|progress| {
        told.set(told.get() + u32::from(progress.done.is_some_and(|done| done.value > 0)));
        ControlFlow::Continue(())
    })
    .expect("it runs");
    assert!(told.get() > 1, "told {} times", told.get());

    let (x, y) = (turned(&x), turned(&y));
    let arpls = BaselineSettings::arpls(stiffness(f64::from(ROWS - 1) / 3.0)).expect("in range");
    let whole = remove_baseline(&Curve::new(&x, &y).expect("rising"), &arpls).expect("a baseline");
    same_bits(&numbers(&made, 0, 0), &turned(&whole.y));
    same_bits(&numbers(&made, 0, 1), &turned(&whole.removed));
    assert_eq!(made.tables[0].relations, [Relation::Replaces(SIGNAL), Relation::TakenFrom(SIGNAL)]);
    assert_eq!(made.findings.notes.len(), 2, "whether it settled, and what it bends over");
}

#[test]
fn a_step_stopped_midway_makes_nothing() {
    let (x, y) = long();
    let table = table(&x, &y);
    let steps = built_in();
    let info = steps.steps().steps.into_iter().find(|info| info.id == "baseline").expect("the step");
    let stop = run(&steps, &info, &[goes_in(&table)], settings("baseline", &[]), &|progress| {
        if progress.done.is_some_and(|done| done.value > 0) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    assert!(matches!(stop, Err(StepError::Run(RunError::Stopped))), "{stop:?}");
}

#[test]
fn each_method_is_that_of_the_curve_crate() {
    let (x, y) = short();
    let curve = Curve::new(&x, &y).expect("rising");
    for (method, direct) in [
        (BaselineMethod::Reweighted, BaselineSettings::arpls(stiffness(200.0))),
        (BaselineMethod::Asymmetric, BaselineSettings::asls(stiffness(200.0), 0.02)),
        (BaselineMethod::Polynomial, BaselineSettings::polynomial(2)),
        (BaselineMethod::PolynomialUnder, BaselineSettings::polynomial_under(2)),
    ] {
        let own = BaselineSettingsOwned {
            method,
            width: Some(200.0),
            asymmetry: 0.02,
            degree: Fixed::<_, _, u8, _>::bounded(2),
            rounds_max: Some(Fixed::<_, _, u16, _>::bounded(80)),
            tolerance: 1e-4,
            left_out: region(150.0, 250.0),
        };
        let made = run_with("baseline", &x, &y, &own).expect("it runs");
        let mask = Region::new(150.0, 250.0).expect("a region");
        let direct = direct
            .and_then(|method| method.without(mask)?.iterations_max(80)?.tolerance(1e-4))
            .expect("in range");
        let direct = remove_baseline(&curve, &direct).expect("a baseline");
        same_bits(&numbers(&made, 0, 0), &direct.y);
        same_bits(&numbers(&made, 0, 1), &direct.removed);
    }
}

#[test]
fn a_polynomial_beside_a_band_left_out_is_the_line_beneath() {
    let x = even(0.0, 1.0, 500);
    let y: Vec<f64> = x.iter().map(|x| 100.0 + 0.2 * x + if (150.0..=250.0).contains(x) { 50.0 } else { 0.0 }).collect();
    let own = BaselineSettingsOwned {
        method: BaselineMethod::Polynomial,
        degree: Fixed::<_, _, u8, _>::bounded(1),
        left_out: region(150.0, 250.0),
        ..BaselineSettingsOwned::default()
    };
    let made = run_with("baseline", &x, &y, &own).expect("it runs");
    near(numbers(&made, 0, 1)[200], 140.0, 1e-9);
    near(numbers(&made, 0, 0)[200], 50.0, 1e-9);
}

#[test]
fn a_wide_band_stays_unless_the_baseline_is_told_to_bend_over_less() {
    let (x, y) = wide_bands();
    let heights = |own: &BaselineSettingsOwned| {
        let made = run_with("baseline", &x, &y, own).expect("it runs");
        let clean = numbers(&made, 0, 0);
        let top = |from: usize, to: usize| clean[from..to].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        // about the two bands
        ([top(1100, 1400), top(1480, 1560)], notes(&made))
    };
    let ([wide, narrow], usual) = heights(&BaselineSettingsOwned::default());
    near(wide, 640.0, 60.0);
    near(narrow, 540.0, 60.0);
    assert!(!usual.contains("doubtful"), "{usual}");
    assert!(usual.contains("told: The baseline bends over 1136.65 1/cm, as follows from the length"), "{usual}");

    let ([wide, _], soft) = heights(&BaselineSettingsOwned { width: Some(110.0), ..BaselineSettingsOwned::default() });
    assert!(wide < 200.0, "{wide} is left of 600");
    assert!(
        soft.contains("doubtful: What stands at 1") && soft.contains("If it is a band, a part of it went"),
        "{soft}"
    );
    let left_out = BaselineSettingsOwned {
        width: Some(110.0),
        left_out: region(900.0, 1900.0),
        ..BaselineSettingsOwned::default()
    };
    let (_, left_out) = heights(&left_out);
    assert!(!left_out.contains("doubtful: What stands"), "{left_out}");
}

#[test]
fn a_baseline_out_of_rounds_says_so() {
    let (x, y) = short();
    let own = BaselineSettingsOwned {
        rounds_max: Some(Fixed::<_, _, u16, _>::bounded(1)),
        ..BaselineSettingsOwned::default()
    };
    let notes = notes(&run_with("baseline", &x, &y, &own).expect("it runs"));
    assert!(notes.starts_with("doubtful: The baseline did not settle: after 1 round "), "{notes}");
    assert!(!notes.contains("told: The baseline settled"), "{notes}");
}

#[test]
fn a_setting_out_of_range_is_named() {
    let (x, y) = short();
    let usual = BaselineSettingsOwned::default;
    let two = DrawnRegionsOwned { unit: "nm".into(), ..region(1.0, 2.0) };
    for (field, settings) in [
        ("width", BaselineSettingsOwned { width: Some(0.0), ..usual() }),
        ("width", BaselineSettingsOwned { width: Some(3.0), ..usual() }),
        ("width", BaselineSettingsOwned { width: Some(1e6), ..usual() }),
        ("asymmetry", BaselineSettingsOwned { asymmetry: 0.5, ..usual() }),
        ("tolerance", BaselineSettingsOwned { tolerance: 1.0, ..usual() }),
        ("method", BaselineSettingsOwned { method: BaselineMethod::Unknown(9), ..usual() }),
        ("left_out", BaselineSettingsOwned { left_out: two, ..usual() }),
        ("left_out", BaselineSettingsOwned { left_out: region(2.0, 1.0), ..usual() }),
    ] {
        assert_eq!(refused_field(run_with("baseline", &x, &y, &settings)).0, field);
    }
}
