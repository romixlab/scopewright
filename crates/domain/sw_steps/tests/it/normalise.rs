//! A curve divided by a height or an area.

use crate::made::{described, even, figure, lorentz, notes, numbers, over, refused_field, region, run_with, same_bits, unfit_reason};
use eventfull_curve::{Curve, NormaliseTo as Direct, Region, normalise};
use eventfull_step_module::api::Relation;
use eventfull_step_module::tables::{ColumnAt, DrawnRegionsOwned};
use sw_steps::{NormaliseSettingsOwned, NormaliseTo};

fn bands() -> (Vec<f64>, Vec<f64>) {
    let x = even(0.0, 1.0, 300);
    let y = over(&x, 0.5, |x| 1.0 + lorentz(x, 80.0, 100.0, 20.0) + lorentz(x, 40.0, 200.0, 20.0));
    (x, y)
}

#[test]
fn every_choice_is_that_of_the_curve_crate_with_its_unit() {
    let (x, y) = bands();
    let curve = Curve::new(&x, &y).expect("rising");
    let within = Region::new(170.0, 230.0).expect("a region");
    for (to, direct, unit, of_divisor) in [
        (NormaliseTo::Largest, Direct::Largest, "", "V"),
        (NormaliseTo::Height, Direct::Height(within), "", "V"),
        // the area of volts over 1/cm is in V/cm, and volts over it are in cm
        (NormaliseTo::Area, Direct::Area(within), "cm", "V/cm"),
    ] {
        let own = NormaliseSettingsOwned { to, region: region(170.0, 230.0) };
        let made = run_with("normalise", &x, &y, &own).expect("it runs");
        let direct = normalise(&curve, direct).expect("above 0");
        same_bits(&numbers(&made, 0, 0), &direct.y);
        assert_eq!(described(&made, 0), [("Signal".to_owned(), unit.to_owned())]);
        assert_eq!(made.tables[0].relations, [Relation::Replaces(ColumnAt { table: 0, column: 1 })]);
        assert_eq!(figure(&made, "Divided by"), (direct.divisor, None, of_divisor.to_owned()));
        let notes = notes(&made);
        assert!(notes.starts_with("told: Every value was divided by the "), "{notes}");
    }
}

#[test]
fn a_curve_below_0_is_refused_with_what_helps() {
    let (x, y) = bands();
    let below: Vec<f64> = y.iter().map(|y| y - 1000.0).collect();
    let why = unfit_reason(run_with("normalise", &x, &below, &NormaliseSettingsOwned::default()));
    assert!(why.contains("Take the baseline away first"), "{why}");
}

#[test]
fn a_setting_out_of_range_is_named() {
    let (x, y) = bands();
    let none = DrawnRegionsOwned::default;
    for (field, to, region) in [
        ("region", NormaliseTo::Height, none()),
        ("region", NormaliseTo::Area, none()),
        ("region", NormaliseTo::Area, region(5.0, 5.0)),
        ("to", NormaliseTo::Unknown(9), none()),
    ] {
        let own = NormaliseSettingsOwned { to, region };
        assert_eq!(refused_field(run_with("normalise", &x, &y, &own)).0, field);
    }
}

#[test]
fn the_greatest_value_needs_no_region_whatever_was_drawn() {
    let (x, y) = bands();
    let plain = run_with("normalise", &x, &y, &NormaliseSettingsOwned::default()).expect("it runs");
    let elsewhere = DrawnRegionsOwned { unit: "nm".into(), ..region(170.0, 230.0) };
    let own = NormaliseSettingsOwned { to: NormaliseTo::Largest, region: elsewhere.clone() };
    let made = run_with("normalise", &x, &y, &own).expect("it runs");
    same_bits(&numbers(&made, 0, 0), &numbers(&plain, 0, 0));
    let own = NormaliseSettingsOwned { to: NormaliseTo::Height, region: elsewhere };
    assert_eq!(refused_field(run_with("normalise", &x, &y, &own)).0, "region");
}
