//! A ripple found and taken away.

use crate::made::{ACROSS, VALUES, even, figure, near, notes, numbers, over, refused_field, region, run_with, same_bits};
use core::f64::consts::TAU;
use eventfull_curve::{Curve, Region, RippleSettings, remove_ripple};
use eventfull_step_module::tables::DrawnRegionsOwned;
use sw_steps::RippleSettingsOwned;

/// A line with noise and a wave of this amplitude and a period of 73.
fn wavy(amplitude: f64) -> (Vec<f64>, Vec<f64>) {
    let x = even(0.0, 1.0, 1001);
    let y = over(&x, 1.0, |x| 300.0 + 0.4 * x + amplitude * (TAU * x / 73.0 + 0.7).sin());
    (x, y)
}

fn periods() -> RippleSettingsOwned {
    RippleSettingsOwned { shortest: 40.0, longest: 120.0, ..RippleSettingsOwned::default() }
}

#[test]
fn a_ripple_is_that_of_the_curve_crate_with_its_period() {
    let (x, y) = wavy(8.0);
    let curve = Curve::new(&x, &y).expect("rising");
    for (own, within) in [
        (periods(), (0.0, 1000.0)),
        (RippleSettingsOwned { region: region(200.0, 900.0), ..periods() }, (200.0, 900.0)),
    ] {
        let made = run_with("ripple", &x, &y, &own).expect("it runs");
        let within = Region::new(within.0, within.1).expect("a region");
        let direct = remove_ripple(&curve, &RippleSettings::new(within, 40.0, 120.0).expect("in range")).expect("clean");
        same_bits(&numbers(&made, 0, 0), &direct.y);
        same_bits(&numbers(&made, 0, 1), &direct.removed);
        let found = direct.found.expect("a ripple");
        assert_eq!(figure(&made, "Period"), (found.period, None, ACROSS.to_owned()));
        assert_eq!(figure(&made, "Mean amplitude"), (found.amplitude, None, VALUES.to_owned()));
        near(found.period, 73.0, 1.0);
        let notes = notes(&made);
        assert!(notes.starts_with("told: A ripple with a period of 7"), "{notes}");
        let share = format!(" {} % of its periods show it.", (found.seen * 100.0).round());
        assert!(notes.contains(&share), "{notes}");
    }
}

#[test]
fn a_ripple_that_drifts_has_a_period_at_each_end() {
    let x = even(0.0, 1.0, 1001);
    // from 1/60 at the start to 1/100 at the end
    let turns = |x: f64| x / 60.0 + (1.0 / 100.0 - 1.0 / 60.0) * x * x / 2000.0;
    let y = over(&x, 1.0, |x| 300.0 + 8.0 * (TAU * turns(x)).sin());
    let own = RippleSettingsOwned { drift: 0.5, ..periods() };
    let made = run_with("ripple", &x, &y, &own).expect("it runs");
    let direct = Region::new(0.0, 1000.0)
        .and_then(|region| RippleSettings::new(region, 40.0, 120.0)?.drift(0.5))
        .expect("in range");
    let direct = remove_ripple(&Curve::new(&x, &y).expect("rising"), &direct).expect("clean");
    same_bits(&numbers(&made, 0, 0), &direct.y);
    same_bits(&numbers(&made, 0, 1), &direct.removed);
    near(figure(&made, "Period at the lower end").0, 60.0, 5.0);
    near(figure(&made, "Period at the upper end").0, 100.0, 8.0);
}

#[test]
fn a_curve_without_a_ripple_stays_and_the_note_says_so() {
    let (x, y) = wavy(0.0);
    let made = run_with("ripple", &x, &y, &periods()).expect("it runs");
    same_bits(&numbers(&made, 0, 0), &y);
    let notes = notes(&made);
    assert!(notes.contains("No ripple with a period from 40 to 120 1/cm was found"), "{notes}");
    assert!(made.findings.figures.is_empty());
}

#[test]
fn too_many_periods_are_refused_with_every_way_out() {
    let x = even(0.0, 1.0, 60_000);
    let y = over(&x, 1.0, |x| 8.0 * (TAU * x / 73.0).sin());
    let own = RippleSettingsOwned {
        shortest: 5.0,
        longest: 5000.0,
        drift: 0.8,
        ..RippleSettingsOwned::default()
    };
    let (field, why) = refused_field(run_with("ripple", &x, &y, &own));
    assert_eq!(field, "shortest");
    for way in ["nearer to each other", "less drift", "a shorter region"] {
        assert!(why.contains(way), "{why}");
    }
}

#[test]
fn a_setting_out_of_range_is_named() {
    let (x, y) = wavy(8.0);
    let usual = periods;
    let elsewhere = DrawnRegionsOwned { unit: "nm".into(), ..region(0.0, 900.0) };
    let mut two = region(0.0, 400.0);
    two.regions.extend(region(500.0, 900.0).regions);
    for (field, settings) in [
        ("shortest", RippleSettingsOwned::default()),
        ("longest", RippleSettingsOwned { longest: 0.0, ..usual() }),
        ("shortest", RippleSettingsOwned { shortest: -1.0, ..usual() }),
        ("longest", RippleSettingsOwned { longest: 30.0, ..usual() }),
        ("longest", RippleSettingsOwned { longest: 300.0, ..usual() }),
        ("longest", RippleSettingsOwned { region: region(0.0, 400.0), ..usual() }),
        ("shortest", RippleSettingsOwned { shortest: 2.0, ..usual() }),
        ("drift", RippleSettingsOwned { drift: 0.9, ..usual() }),
        ("least", RippleSettingsOwned { least: -1.0, ..usual() }),
        ("region", RippleSettingsOwned { region: elsewhere, ..usual() }),
        ("region", RippleSettingsOwned { region: two, ..usual() }),
    ] {
        assert_eq!(refused_field(run_with("ripple", &x, &y, &settings)).0, field, "{settings:?}");
    }
}
