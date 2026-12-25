//! Smoothing and derivatives.

use crate::made::{described, even, lorentz, near, notes, numbers, over, refused_field, run_with, same_bits};
use eventfull_curve::{Curve, SmoothSettings as Direct, smooth};
use eventfull_step_module::api::Relation;
use eventfull_step_module::tables::ColumnAt;
use exact_units::{Count, Fixed};
use sw_steps::SmoothSettings;

const SIGNAL: ColumnAt = ColumnAt { table: 0, column: 1 };

fn settings(window: u16, degree: u8, derivative: u8) -> SmoothSettings {
    SmoothSettings {
        window: Count::<_, u16, _>::bounded(window),
        degree: Fixed::<_, _, u8, _>::bounded(degree),
        derivative: Fixed::<_, _, u8, _>::bounded(derivative),
    }
}

#[test]
fn a_smooth_curve_is_that_of_the_curve_crate() {
    let x = even(0.0, 1.0, 200);
    let y = over(&x, 2.0, |x| lorentz(x, 100.0, 80.0, 30.0));
    let made = run_with("smooth", &x, &y, &settings(9, 3, 0)).expect("it runs");
    let direct = smooth(&Curve::new(&x, &y).expect("rising"), &Direct::new(9, 3).expect("in range")).expect("smooth");
    same_bits(&numbers(&made, 0, 0), &direct.y);
    same_bits(&numbers(&made, 0, 1), &direct.removed);
    assert_eq!(made.tables[0].relations, [Relation::Replaces(SIGNAL), Relation::TakenFrom(SIGNAL)]);
    let notes = notes(&made);
    assert!(notes.contains("the errors of a fit to them are too small"), "{notes}");
}

#[test]
fn the_slope_and_the_bend_of_a_parabola_carry_their_units() {
    let x = even(0.0, 0.5, 60);
    let y: Vec<f64> = x.iter().map(|x| 3.0 * x * x).collect();
    let curve = Curve::new(&x, &y).expect("rising");
    for (order, unit, at_ten) in [(1_u8, "V·cm", 60.0), (2, "V·cm²", 6.0)] {
        let made = run_with("smooth", &x, &y, &settings(5, 2, order)).expect("it runs");
        let direct = Direct::new(5, 2).and_then(|direct| direct.derivative(usize::from(order))).expect("in range");
        let direct = smooth(&curve, &direct).expect("smooth");
        same_bits(&numbers(&made, 0, 0), &direct.y);
        near(numbers(&made, 0, 0)[20], at_ten, 1e-6);
        assert_eq!(described(&made, 0)[0], (format!("Signal derivative {order}"), unit.to_owned()));
        assert_eq!(made.tables[0].relations, [Relation::New, Relation::TakenFrom(SIGNAL)]);
    }
}

#[test]
fn rows_without_enough_neighbours_are_counted() {
    let x = even(0.0, 1.0, 40);
    let mut y = x.clone();
    for row in [10, 11, 13, 14] {
        y[row] = f64::NAN;
    }
    // of the window of row 12 only the row itself is there
    let made = run_with("smooth", &x, &y, &settings(5, 2, 0)).expect("it runs");
    let notes = notes(&made);
    assert!(numbers(&made, 0, 0)[12].is_nan());
    assert!(notes.contains("beside missing cells have no value now"), "{notes}");
}

#[test]
fn a_setting_out_of_range_is_named() {
    let x = even(0.0, 1.0, 40);
    for (field, settings) in [
        ("window", settings(8, 2, 0)),
        ("degree", settings(3, 4, 0)),
        ("derivative", settings(9, 2, 3)),
    ] {
        assert_eq!(refused_field(run_with("smooth", &x, &x, &settings)).0, field);
    }
}
