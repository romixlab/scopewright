//! A band asked for at a known place.

use crate::made::{
    ACROSS, described, even, goes_in, lorentz, near, notes, numbers, over, refused_field, region, run_on, run_with, same_bits, turned,
    unfit_reason,
};
use core::f64::consts::{FRAC_PI_2, TAU};
use eventfull_curve::{Answer, Curve, KnownBand, KnownBandSettings, Noise, Shape, known_band};
use eventfull_dataset::{Column, ColumnIndex, Columns, Conditions, HeldTable, Role, Values};
use eventfull_step_module::tables::{DrawnBand, DrawnBandsOwned};
use eventfull_step_module::value;
use exact_units::Count;
use sw_step_run::{GoesIn, Made, StepError};
use sw_steps::KnownSettingsOwned;

/// Asks for a band at 1590 that is 40 wide.
fn asked() -> KnownSettingsOwned {
    let band = DrawnBand { place: 1590.0, width: 40.0, height: None };
    KnownSettingsOwned {
        band: DrawnBandsOwned { unit: ACROSS.into(), bands: vec![band] },
        ..KnownSettingsOwned::default()
    }
}

/// A sloping background with noise and a band of this height at 1590, 40 wide.
fn curve(height: f64) -> (Vec<f64>, Vec<f64>) {
    let x = even(1000.0, 1.0, 1200);
    let y = over(&x, 10.0, |x| 900.0 + 0.3 * x + lorentz(x, height, 1590.0, 40.0));
    (x, y)
}

fn direct(x: &[f64], y: &[f64], noise: Noise<'_>) -> KnownBand {
    let settings = KnownBandSettings::new(Shape::Lorentz, 1590.0, 40.0).expect("in range");
    known_band(&Curve::new(x, y).expect("rising"), &settings, noise).expect("an answer")
}

#[test]
fn a_band_that_stands_has_the_height_of_the_curve_crate() {
    let (x, y) = curve(60.0);
    let made = run_with("known", &x, &y, &asked()).expect("it runs");
    let direct = direct(&x, &y, Noise::FromResiduals);
    let Answer::Stands(height) = direct.answer else {
        panic!("{:?}", direct.answer)
    };
    let [band] = &made.findings.bands[..] else {
        panic!("{:?}", made.findings.bands)
    };
    assert_eq!((band.height.value, band.height.error), (height.value, height.error));
    near(band.height.value, 60.0, 4.0 * height.error.expect("an error"));
    near(band.area.value, FRAC_PI_2 * 40.0 * height.value, 1e-9 * band.area.value);
    assert_eq!((band.place.value, band.place.error, band.width.value, band.width.error), (1590.0, None, 40.0, None));
    assert!(made.findings.limits.is_empty(), "a height is no limit");
    let said = notes(&made);
    assert!(said.contains("told: A band stands at 1590 1/cm. Its height is "), "{said}");
    let names: Vec<String> = described(&made, 0).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["Signal with the band", "Signal under the band"]);
    let fitted = numbers(&made, 0, 0);
    assert_eq!(fitted[590].to_bits(), direct.fitted[590].to_bits());
    assert!(fitted[0].is_nan(), "nothing out of reach");
}

#[test]
fn one_that_does_not_show_has_a_limit_and_no_height() {
    let (x, y) = curve(0.0);
    let made = run_with("known", &x, &y, &asked()).expect("it runs");
    let Answer::AtMost(most) = direct(&x, &y, Noise::FromResiduals).answer else {
        panic!("it stands")
    };
    assert!(made.findings.bands.is_empty() && made.findings.figures.is_empty(), "{:?}", made.findings);
    let [height, area] = &made.findings.limits[..] else {
        panic!("{:?}", made.findings.limits)
    };
    assert_eq!((height.name.as_str(), height.unit.as_str(), height.at_most), ("Height at 1590 1/cm", "V", most));
    assert_eq!((area.name.as_str(), area.unit.as_str()), ("Area at 1590 1/cm", "V/cm"));
    near(area.at_most, FRAC_PI_2 * 40.0 * most, 1e-9 * area.at_most);
    assert_eq!(height.confidence.get(), 950_000);
    assert!(most > 0.0 && most < 10.0, "{most}");
    let said = notes(&made);
    assert!(said.starts_with("told: No band shows at 1590 1/cm. One that is there is at most "), "{said}");
    assert!(said.contains("with a chance of 95 %"), "{said}");
}

#[test]
fn a_ripple_raises_the_limit_and_is_told() {
    let (x, y) = curve(0.0);
    let rippled: Vec<f64> = x.iter().zip(&y).map(|(x, y)| y + 40.0 * (TAU * x / 130.0).sin()).collect();
    let most = |y: &[f64]| {
        let made = run_with("known", &x, y, &asked()).expect("it runs");
        (made.findings.limits.first().expect("a limit").at_most, notes(&made))
    };
    let ((plain, _), (rough, said)) = (most(&y), most(&rippled));
    assert!(rough > 5.0 * plain, "{rough} beside {plain}");
    assert!(said.contains("so the curve has a ripple, a rough baseline or other bands"), "{said}");
}

#[test]
fn another_band_is_left_out() {
    let (x, y) = curve(60.0);
    let y: Vec<f64> = x.iter().zip(&y).map(|(x, y)| y + lorentz(*x, 4000.0, 1850.0, 50.0)).collect();
    let made = run_with("known", &x, &y, &asked()).expect("it runs");
    assert!(made.findings.bands.is_empty(), "{:?}", made.findings.bands);
    let own = KnownSettingsOwned { left_out: region(1720.0, 2200.0), ..asked() };
    let made = run_with("known", &x, &y, &own).expect("it runs");
    assert_eq!(made.findings.bands.len(), 1, "{}", notes(&made));
}

/// The curve with a column of errors.
fn with_errors(x: &[f64], y: &[f64], errors: &[f64], own: &KnownSettingsOwned) -> Result<Made, StepError> {
    let columns = Columns::new(vec![
        Column::number("Shift", ACROSS).role(Role::Independent),
        Column::number("Signal", "V"),
        Column::number("Error", "V").role(Role::ErrorOf("Signal".into())),
    ]);
    let cells = [x, y, errors].map(|cells| Values::Numbers(cells.to_vec())).to_vec();
    let table = HeldTable::new(columns.expect("three columns"), Conditions::default(), cells).expect("a table");
    let mut columns = goes_in(&table).columns;
    columns.push((ColumnIndex::new(2), 2));
    run_on("known", &[GoesIn { columns, ..goes_in(&table) }], &[value(own).expect("it has bytes")])
}

#[test]
fn the_error_of_each_row_counts_where_there_is_one() {
    let (x, y) = curve(60.0);
    let errors: Vec<f64> = (0..1200).map(|row| if row % 3 == 0 { 2.0 } else { 9.0 }).collect();
    let direct = direct(&x, &y, Noise::PerRow(&errors));
    let made = with_errors(&x, &y, &errors, &asked()).expect("it runs");
    assert_eq!(made.findings.bands[0].height.value, direct.height);
    let said = notes(&made);
    assert!(said.contains("the column of errors"), "{said}");
    // a table that falls along the axis has its errors falling too
    let falling = with_errors(&turned(&x), &turned(&y), &turned(&errors), &asked()).expect("it runs");
    assert_eq!(falling.findings, made.findings);
    same_bits(&turned(&numbers(&falling, 0, 0))[430..750], &numbers(&made, 0, 0)[430..750]);
    // a noise that was given goes first
    let given = with_errors(&x, &y, &errors, &KnownSettingsOwned { noise: Some(6.0), ..asked() }).expect("it runs");
    assert!(notes(&given).contains("the noise you gave"), "{}", notes(&given));
    let mut missing = errors;
    missing[600] = f64::NAN;
    assert!(unfit_reason(with_errors(&x, &y, &missing, &asked())).contains("An error is missing"));
}

#[test]
fn what_can_mislead_is_told() {
    let (x, y) = curve(60.0);
    let alone = KnownSettingsOwned { places_beside: Count::<_, u8, _>::bounded(0), ..asked() };
    let said = notes(&run_with("known", &x, &y, &alone).expect("it runs"));
    assert!(
        said.contains("doubtful: The error rests on the scatter of the curve about the fit alone. No places"),
        "{said}"
    );
    // two rows of a cosmic ray stand as a band of four
    let mut narrow = asked();
    narrow.band.bands[0].width = 4.0;
    let (x, mut y) = curve(0.0);
    y[590] += 200.0;
    y[591] += 150.0;
    let made = run_with("known", &x, &y, &narrow).expect("it runs");
    assert_eq!(made.findings.bands.len(), 1, "{:?}", made.findings);
    let said = notes(&made);
    assert!(
        said.contains("doubtful: The band is less than 5 rows wide: a spike of one or two rows can pass for it."),
        "{said}"
    );
}

#[test]
fn what_cannot_be_asked_is_refused_by_its_field() {
    let (x, y) = curve(60.0);
    let band = |place, width| {
        let mut own = asked();
        own.band.bands[0] = DrawnBand { place, width, height: None };
        own
    };
    for (field, own) in [
        ("band", KnownSettingsOwned { band: DrawnBandsOwned::default(), ..asked() }),
        ("band", band(3000.0, 40.0)),
        ("band", band(1590.0, 0.0)),
        ("band", band(1590.0, 0.5)),
        ("baseline", band(1590.0, 9000.0)),
        ("left_out", KnownSettingsOwned { left_out: region(1500.0, 1600.0), ..asked() }),
        ("reach", KnownSettingsOwned { reach: 1.0, ..asked() }),
        ("noise", KnownSettingsOwned { noise: Some(0.0), ..asked() }),
        ("confidence", KnownSettingsOwned { confidence: 1.0, ..asked() }),
    ] {
        assert_eq!(refused_field(run_with("known", &x, &y, &own)).0, field, "{own:?}");
    }
}
