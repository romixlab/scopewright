//! Bands found.

use crate::made::{even, lorentz, near, notes, over, refused_field, run_with};
use eventfull_curve::{Curve, FindSettings as Direct, find_bands};
use exact_units::Count;
use sw_steps::FindSettings;

fn bands() -> (Vec<f64>, Vec<f64>) {
    let x = even(0.0, 1.0, 400);
    let y = over(&x, 0.5, |x| lorentz(x, 100.0, 120.0, 20.0) + lorentz(x, 60.0, 280.0, 30.0));
    (x, y)
}

/// A search that leaves the noise alone.
fn settings() -> FindSettings {
    FindSettings {
        window: Count::<_, u16, _>::bounded(11),
        height_least: 10.0,
        ..FindSettings::default()
    }
}

#[test]
fn the_bands_are_those_of_the_curve_crate() {
    let (x, y) = bands();
    let made = run_with("find", &x, &y, &settings()).expect("it runs");
    let direct = Direct::new(11).and_then(|direct| direct.prominence(10.0)).expect("in range");
    let direct = find_bands(&Curve::new(&x, &y).expect("rising"), &direct).expect("bands");
    assert!(made.tables.is_empty(), "the curve stays as it is");
    let found = &made.findings.bands;
    assert_eq!((found.len(), direct.bands.len()), (2, 2), "{found:?}");
    for (band, direct) in found.iter().zip(&direct.bands) {
        assert_eq!(
            (band.place.value, band.height.value, band.width.value),
            (direct.centre, direct.height, direct.width)
        );
        assert_eq!((band.place.error, band.height.error, band.width.error), (None, None, None));
        // the area of a Lorentz band is at the upper end of what the estimate allows
        let area = core::f64::consts::FRAC_PI_2 * direct.height * direct.width;
        near(band.area.value + band.area.error.expect("a guess has one"), area, 1e-9 * area);
    }
    near(found[0].place.value, 120.0, 3.0);
    near(found[1].place.value, 280.0, 3.0);
    let notes = notes(&made);
    assert!(notes.contains("told: 2 bands found. The noise of the curve is"), "{notes}");
}

#[test]
fn bands_over_the_number_to_give_are_told() {
    let (x, y) = bands();
    let made = run_with("find", &x, &y, &FindSettings { bands_max: Count::<_, u8, _>::bounded(1), ..settings() }).expect("it runs");
    near(made.findings.bands[0].place.value, 120.0, 3.0);
    let notes = notes(&made);
    assert!(notes.contains("doubtful: 1 band more passed the search"), "{notes}");
}

#[test]
fn nothing_found_is_said() {
    let x = even(0.0, 1.0, 400);
    let made = run_with("find", &x, &over(&x, 0.5, |_| 3.0), &settings()).expect("it runs");
    assert!(made.findings.bands.is_empty());
    let notes = notes(&made);
    assert!(notes.starts_with("told: No band was found: nothing stands out by 5 times"), "{notes}");
}

#[test]
fn a_setting_out_of_range_is_named() {
    let (x, y) = bands();
    let usual = settings();
    for (field, settings) in [
        ("window", FindSettings { window: Count::<_, u16, _>::bounded(8), ..usual }),
        ("threshold", FindSettings { threshold: 0.0, ..usual }),
        ("height_least", FindSettings { height_least: -1.0, ..usual }),
        ("width_least", FindSettings { width_least: -1.0, ..usual }),
        ("width_most", FindSettings { width_least: 9.0, width_most: Some(9.0), ..usual }),
    ] {
        assert_eq!(refused_field(run_with("find", &x, &y, &settings)).0, field);
    }
}
