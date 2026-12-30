//! Bands fitted, from drawn starts and from found ones.

use crate::made::{
    described, even, figure, lorentz, near, notes, numbers, over, refused_field, region, run_with, same_bits, turned, unfit_reason,
    wide_bands,
};
use eventfull_curve::{Band, Curve, Fit, FitSettings, Noise, Outcome, Parameter, Region, Role, fit_bands};
use eventfull_step_module::api::Relation;
use eventfull_step_module::tables::{ColumnAt, DrawnBand, DrawnBandsOwned, DrawnRegionsOwned};
use exact_units::{Count, Fixed};
use sw_steps::{BandShape, FitSettingsOwned};

const SIGNAL: ColumnAt = ColumnAt { table: 0, column: 1 };

/// Bands of 100 at 120 and of 60 at 190, 20 and 30 wide, on a line, with noise.
fn bands() -> (Vec<f64>, Vec<f64>) {
    let x = even(0.0, 1.0, 320);
    let y = over(&x, 0.8, |x| 20.0 + 0.05 * x + lorentz(x, 100.0, 120.0, 20.0) + lorentz(x, 60.0, 190.0, 30.0));
    (x, y)
}

fn drawn(bands: &[(f64, f64, Option<f64>)]) -> DrawnBandsOwned {
    let band = |(place, width, height): &(f64, f64, Option<f64>)| DrawnBand { place: *place, width: *width, height: *height };
    DrawnBandsOwned { unit: "1/cm".into(), bands: bands.iter().map(band).collect() }
}

fn started() -> FitSettingsOwned {
    let start = drawn(&[(116.0, 15.0, Some(80.0)), (195.0, 40.0, Some(50.0))]);
    FitSettingsOwned { start, ..FitSettingsOwned::default() }
}

/// The same fit by the curve crate.
fn direct(x: &[f64], y: &[f64], change: impl Fn(FitSettings) -> FitSettings) -> Fit {
    direct_in(x, y, 319.0, change)
}

/// [direct] over a region of this length.
fn direct_in(x: &[f64], y: &[f64], length: f64, change: impl Fn(FitSettings) -> FitSettings) -> Fit {
    let up = |height: f64| Parameter::from(height).between(0.0, f64::INFINITY);
    let width = |width: f64| Parameter::from(width).between(1.0, 2.0 * length);
    let bands = vec![
        Band::lorentz(up(80.0), 116.0, width(15.0)),
        Band::lorentz(up(50.0), 195.0, width(40.0)),
    ];
    let settings = FitSettings::new(bands).and_then(|settings| settings.baseline(1)).expect("in range");
    fit_bands(&Curve::new(x, y).expect("rising"), &change(settings), Noise::FromResiduals).expect("a fit")
}

#[test]
fn a_fit_from_drawn_bands_is_that_of_the_curve_crate() {
    let (x, y) = bands();
    let made = run_with("fit", &x, &y, &started()).expect("it runs");
    let fit = direct(&x, &y, |settings| settings);
    assert_eq!(fit.outcome, Outcome::Converged);
    same_bits(&numbers(&made, 0, 0), &fit.fitted);
    same_bits(&numbers(&made, 0, 1), &fit.residuals);
    same_bits(&numbers(&made, 0, 2), &fit.baseline_curve);
    for (band, column) in fit.bands.iter().zip(3..) {
        let on_baseline: Vec<f64> = band.at(&x).iter().zip(&fit.baseline_curve).map(|(band, baseline)| band + baseline).collect();
        same_bits(&numbers(&made, 0, column), &on_baseline);
    }
    let over = Relation::Over(SIGNAL);
    assert_eq!(made.tables[0].relations, [over, Relation::New, over, over, over]);
    let names: Vec<String> = described(&made, 0).into_iter().map(|(name, _)| name).collect();
    assert_eq!(
        names,
        [
            "Signal fit",
            "Signal rest",
            "Signal fitted baseline",
            "Signal band 1",
            "Signal band 2"
        ]
    );
}

#[test]
fn bands_come_with_errors_ratios_and_the_noise_in_words() {
    let (x, y) = bands();
    let made = run_with("fit", &x, &y, &started()).expect("it runs");
    let fit = direct(&x, &y, |settings| settings);
    for ((found, fitted), (place, height, width)) in
        made.findings.bands.iter().zip(&fit.bands).zip([(120.0, 100.0, 20.0), (190.0, 60.0, 30.0)])
    {
        let centre = fitted.get(Role::Centre).expect("every shape has one");
        assert_eq!((found.place.value, found.place.error), (centre.value, centre.error));
        assert_eq!((found.area.value, found.area.error), (fitted.area.value, fitted.area.error));
        for (measure, real) in [(found.place, place), (found.height, height), (found.width, width)] {
            near(measure.value, real, 5.0 * measure.error.expect("a converged fit has errors"));
        }
    }
    let ratio = fit.area_ratio(1, 0).expect("two bands");
    assert_eq!(figure(&made, "Area of band 2 over band 1"), (ratio.value, ratio.error, String::new()));
    let ratio = fit.height_ratio(1, 0).expect("two bands");
    assert_eq!(figure(&made, "Height of band 2 over band 1"), (ratio.value, ratio.error, String::new()));
    let notes = notes(&made);
    assert!(notes.starts_with("told: The fit converged after "), "{notes}");
    assert!(notes.contains("told: The errors rest on a noise of 0."), "{notes}");
    assert!(!notes.contains("failed") && !notes.contains("did not"), "{notes}");
}

/// Whoever takes a ratio of two bands later has its error from this.
#[test]
fn bands_fitted_together_say_how_their_errors_go_together() {
    let (x, y) = bands();
    let made = run_with("fit", &x, &y, &started()).expect("it runs");
    let fit = direct(&x, &y, |settings| settings);
    let [pair] = made.findings.band_pairs[..] else {
        panic!("two bands are one pair: {:?}", made.findings.band_pairs)
    };
    assert_eq!((pair.one, pair.other), (0, 1));
    assert!(pair.area_correlation.is_some() && pair.height_correlation.is_some(), "{pair:?}");
    assert_eq!(pair.area_correlation, fit.area_correlation(0, 1));
    assert_eq!(pair.height_correlation, fit.height_correlation(0, 1));
}

/// A step that works on bands takes them from a table, as findings go to no other step.
#[test]
fn the_bands_come_as_a_table_where_it_is_asked_for() {
    let (x, y) = bands();
    let without = run_with("fit", &x, &y, &started()).expect("it runs");
    assert_eq!(without.tables.len(), 1);
    let made = run_with("fit", &x, &y, &FitSettingsOwned { bands_table: true, ..started() }).expect("it runs");
    assert_eq!(made.findings, without.findings);
    same_bits(&numbers(&made, 0, 0), &numbers(&without, 0, 0));

    let said = |name: &str, unit: &str| (name.to_owned(), unit.to_owned());
    let expected = [
        said("Place", "1/cm"),
        said("Place error", "1/cm"),
        said("Width", "1/cm"),
        said("Width error", "1/cm"),
        said("Height", "V"),
        said("Height error", "V"),
        said("Area", "V/cm"),
        said("Area error", "V/cm"),
        said("Height correlation", ""),
        said("Area correlation", ""),
    ];
    assert_eq!(described(&made, 1), expected);
    assert_eq!(made.tables[1].relations[0], Relation::Replaces(ColumnAt { table: 0, column: 0 }));
    let fit = direct(&x, &y, |settings| settings);
    let column = |at: u32| numbers(&made, 1, at);
    let of = |part: fn(&eventfull_curve::FittedBand) -> f64| -> Vec<f64> { fit.bands.iter().map(part).collect() };
    same_bits(&column(0), &of(|band| band.get(Role::Centre).expect("a place").value));
    same_bits(&column(5), &of(|band| band.get(Role::Height).and_then(|height| height.error).expect("an error")));
    same_bits(&column(6), &of(|band| band.area.value));
    // the first band is the highest, so the one the second is held against
    near(column(9)[0], 1.0, 1e-9);
    same_bits(&column(9)[1..], &[fit.area_correlation(1, 0).expect("both have an error")]);
}

/// Without errors nothing is known of how they go together, and the cells are missing.
#[test]
fn a_table_of_bands_has_no_errors_where_the_fit_has_none() {
    let (x, y) = bands();
    let own = FitSettingsOwned {
        bands_table: true,
        rounds_max: Fixed::<_, _, u16, _>::bounded(1),
        ..started()
    };
    let made = run_with("fit", &x, &y, &own).expect("it runs");
    for column in [1, 3, 5, 7, 8, 9] {
        assert!(numbers(&made, 1, column).iter().all(|error| error.is_nan()), "column {column}");
    }
    assert!(numbers(&made, 1, 0).iter().all(|place| place.is_finite()));
}

#[test]
fn a_fit_finds_its_bands_by_itself() {
    let (x, y) = bands();
    let made = run_with("fit", &x, &y, &FitSettingsOwned::default()).expect("it runs");
    let near_to = |place: f64| made.findings.bands.iter().any(|band| (band.place.value - place).abs() < 1.0);
    assert!(near_to(120.0) && near_to(190.0), "{:?}", made.findings.bands);
    let notes = notes(&made);
    assert!(notes.contains("that the search found"), "{notes}");
    assert_eq!(made.tables[0].relations.len(), 3, "bands that were not drawn have no column");
}

#[test]
fn a_height_not_drawn_is_read_off_the_curve() {
    let (x, y) = bands();
    let start = drawn(&[(116.0, 15.0, None), (195.0, 40.0, None)]);
    let made = run_with("fit", &x, &y, &FitSettingsOwned { start, ..FitSettingsOwned::default() }).expect("it runs");
    near(made.findings.bands[0].height.value, 100.0, 2.0);
    near(made.findings.bands[1].height.value, 60.0, 2.0);
}

#[test]
fn a_region_a_missing_cell_and_a_falling_axis_give_the_same_fit() {
    let (x, mut y) = bands();
    y[125] = f64::NAN;
    let own = FitSettingsOwned { region: region(60.0, 260.0), ..started() };
    let fit = direct_in(&x, &y, 200.0, |settings| settings.region(Region::new(60.0, 260.0).expect("a region")));
    let made = run_with("fit", &turned(&x), &turned(&y), &own).expect("it runs");
    let (fitted, rest) = (turned(&numbers(&made, 0, 0)), turned(&numbers(&made, 0, 1)));
    same_bits(&fitted, &fit.fitted);
    same_bits(&rest, &fit.residuals);
    assert!(rest[125].is_nan() && fitted[125].is_finite() && fitted[30].is_nan());
}

#[test]
fn a_fit_that_does_not_converge_gives_no_errors_and_says_so() {
    let (x, y) = bands();
    let made = run_with("fit", &x, &y, &FitSettingsOwned { rounds_max: Fixed::<_, _, u16, _>::bounded(1), ..started() }).expect("it runs");
    let fit = direct(&x, &y, |settings| settings.iterations_max(1).expect("in range"));
    assert_eq!(fit.outcome, Outcome::RoundsRanOut);
    same_bits(&numbers(&made, 0, 0), &fit.fitted);
    assert!(made.findings.bands.iter().all(|band| band.place.error.is_none() && band.area.error.is_none()));
    assert!(made.findings.band_pairs.is_empty(), "nothing is known of errors that are not there");
    let notes = notes(&made);
    assert!(notes.starts_with("failed: The fit did not converge: after 1 round "), "{notes}");
    assert!(!notes.contains("The errors rest on"), "{notes}");
}

#[test]
fn ratios_are_given_over_one_band() {
    let (x, y) = bands();
    let ratios = |own: &FitSettingsOwned| -> Vec<String> {
        let made = run_with("fit", &x, &y, own).expect("it runs");
        let names = made.findings.figures.iter().map(|figure| figure.name.clone());
        names.filter(|name| name.contains(" over ")).collect()
    };
    let start = drawn(&[(116.0, 15.0, Some(80.0)), (195.0, 40.0, Some(50.0)), (260.0, 20.0, Some(1.0))]);
    let three = FitSettingsOwned { start, ..FitSettingsOwned::default() };
    assert_eq!(
        ratios(&three),
        [
            "Area of band 2 over band 1",
            "Height of band 2 over band 1",
            "Area of band 3 over band 1",
            "Height of band 3 over band 1"
        ]
    );
    let second = FitSettingsOwned { reference: Some(Count::<_, u8, _>::bounded(2)), ..started() };
    assert_eq!(ratios(&second), ["Area of band 1 over band 2", "Height of band 1 over band 2"]);

    let none = Some(Count::<_, u8, _>::bounded(9));
    for own in [
        FitSettingsOwned { reference: none, ..started() },
        FitSettingsOwned { reference: none, ..FitSettingsOwned::default() },
    ] {
        let (field, why) = refused_field(run_with("fit", &x, &y, &own));
        assert_eq!(field, "reference");
        assert!(why.starts_with("There is no band 9 "), "{why}");
    }
}

#[test]
fn a_band_as_narrow_as_a_spike_is_doubtful() {
    let x = even(90.0, 0.993, 3435);
    let y = over(&x, 40.0, |x| {
        28_000.0 + 300.0 * (core::f64::consts::TAU * x / 65.0).sin() + if (519.9..521.9).contains(&x) { 400.0 } else { 0.0 }
    });
    let own = FitSettingsOwned {
        start: drawn(&[(520.0, 4.0, None)]),
        region: region(500.0, 540.0),
        baseline: Some(Fixed::<_, _, u8, _>::bounded(4)),
        ..FitSettingsOwned::default()
    };
    let made = run_with("fit", &x, &y, &own).expect("it runs");
    let band = &made.findings.bands[0];
    assert!(band.width.value >= 0.992 && band.height.value < 2000.0, "{band:?}");
    let notes = notes(&made);
    assert!(notes.contains("wide, less than 3 rows: it cannot be told from a spike."), "{notes}");
}

#[test]
fn a_band_as_wide_as_the_region_is_doubtful() {
    let (x, y) = wide_bands();
    let start = drawn(&[(1325.0, 200.0, None)]);
    let fit = |from, to| {
        let own = FitSettingsOwned {
            start: start.clone(),
            region: region(from, to),
            ..FitSettingsOwned::default()
        };
        notes(&run_with("fit", &x, &y, &own).expect("it runs"))
    };
    let narrow = fit(1200.0, 1450.0);
    assert!(narrow.contains("it can stand in for the baseline"), "{narrow}");
    let wide = fit(200.0, 1450.0);
    assert!(!wide.contains("it can stand in for the baseline"), "{wide}");
}

#[test]
fn a_width_at_its_bound_is_named() {
    let (x, y) = bands();
    let made = run_with("fit", &x, &y, &FitSettingsOwned { width_most: Some(25.0), ..started() }).expect("it runs");
    assert_eq!((made.findings.bands[1].width.value, made.findings.bands[1].width.error), (25.0, None));
    let notes = notes(&made);
    assert!(
        notes.contains("doubtful: Band 2: its width stands at the greatest value allowed, 25 1/cm."),
        "{notes}"
    );
}

/// Bands of half a Lorentz and half a Gauss band each, on a line, with noise.
fn mixed() -> (Vec<f64>, Vec<f64>) {
    let gauss =
        |x: f64, height: f64, centre: f64, width: f64| height * (-4.0 * core::f64::consts::LN_2 * ((x - centre) / width).powi(2)).exp();
    let half = |x, height, centre, width| f64::midpoint(lorentz(x, height, centre, width), gauss(x, height, centre, width));
    let x = even(0.0, 1.0, 320);
    let y = over(&x, 0.8, |x| 20.0 + 0.05 * x + half(x, 100.0, 120.0, 20.0) + half(x, 60.0, 190.0, 30.0));
    (x, y)
}

#[test]
fn a_shape_of_two_parts_tells_both() {
    let (x, y) = mixed();
    // noise spread evenly from -0.8 to 0.8 has this standard deviation
    let noise = Some(0.8 / 3.0_f64.sqrt());
    let own = FitSettingsOwned { shape: BandShape::PseudoVoigt, noise, ..started() };
    let made = run_with("fit", &x, &y, &own).expect("it runs");
    let (share, error, _) = figure(&made, "Share of Lorentz");
    near(share, 0.5, 5.0 * error.expect("a converged fit has errors"));
    near(figure(&made, "Reduced chi squared").0, 1.0, 0.5);
    let notes = notes(&made);
    assert!(notes.contains("told: The errors rest on the noise you gave."), "{notes}");

    let voigt = FitSettingsOwned { shape: BandShape::Voigt, ..started() };
    let made = run_with("fit", &x, &y, &voigt).expect("it runs");
    for name in ["Width of the Gauss part", "Width of the Lorentz part"] {
        let (width, _, unit) = figure(&made, name);
        assert!(width > 1.0 && width < 20.0 && unit == "1/cm", "{name}: {width} {unit}");
    }
    near(made.findings.bands[0].width.value, 20.0, 1.0);
}

#[test]
fn a_curve_without_bands_is_refused_with_what_helps() {
    let x = even(0.0, 1.0, 320);
    // a hollow has no top
    let y: Vec<f64> = x.iter().map(|x| (x - 160.0) * (x - 160.0)).collect();
    let why = unfit_reason(run_with("fit", &x, &y, &FitSettingsOwned::default()));
    assert!(why.contains("No band was found to start from"), "{why}");
}

#[test]
fn a_setting_out_of_range_is_named() {
    let (x, y) = bands();
    let elsewhere = DrawnBandsOwned { unit: "nm".into(), ..started().start };
    let with = |start: DrawnBandsOwned| FitSettingsOwned { start, ..FitSettingsOwned::default() };
    let mut two = region(0.0, 100.0);
    two.regions.extend(region(150.0, 300.0).regions);
    for (field, settings) in [
        ("shape", FitSettingsOwned { shape: BandShape::Unknown(9), ..started() }),
        ("noise", FitSettingsOwned { noise: Some(0.0), ..started() }),
        ("moves_most", FitSettingsOwned { moves_most: Some(-1.0), ..started() }),
        ("width_least", FitSettingsOwned { width_least: Some(f64::NAN), ..started() }),
        ("width_least", FitSettingsOwned { width_least: Some(1e6), ..started() }),
        ("width_most", FitSettingsOwned { width_least: Some(9.0), width_most: Some(8.0), ..started() }),
        ("start", with(elsewhere)),
        ("start", with(drawn(&[(120.0, 0.0, None)]))),
        ("start", with(drawn(&[(120.0, 9.0, Some(-5.0))]))),
        ("start", with(drawn(&[(900.0, 9.0, Some(5.0))]))),
        ("start", FitSettingsOwned { region: region(150.0, 300.0), ..started() }),
        ("region", FitSettingsOwned { region: two, ..FitSettingsOwned::default() }),
        (
            "region",
            FitSettingsOwned {
                region: DrawnRegionsOwned { unit: "nm".into(), ..region(60.0, 260.0) },
                ..started()
            },
        ),
    ] {
        assert_eq!(refused_field(run_with("fit", &x, &y, &settings)).0, field, "{settings:?}");
    }
}

#[test]
fn a_band_beyond_the_rows_with_a_value_is_named() {
    let (x, y) = bands();
    let start = drawn(&[(116.0, 15.0, Some(80.0)), (900.0, 9.0, Some(5.0))]);
    // the region reaches past the last row, so the place is in it
    let wide = region(0.0, 1000.0);
    for (region, moves_most) in [
        (DrawnRegionsOwned::default(), None),
        (DrawnRegionsOwned::default(), Some(5.0)),
        (wide, Some(5.0)),
    ] {
        let own = FitSettingsOwned {
            start: start.clone(),
            region,
            moves_most,
            ..FitSettingsOwned::default()
        };
        let (field, why) = refused_field(run_with("fit", &x, &y, &own));
        assert_eq!(field, "start");
        assert!(why.starts_with("Band 2 is outside the rows with a value, which run from 0 to 319 "), "{why}");
    }
}

#[test]
fn a_way_too_short_for_the_axis_is_named() {
    let (x, y) = bands();
    let own = FitSettingsOwned { moves_most: Some(1e-20), ..started() };
    assert_eq!(refused_field(run_with("fit", &x, &y, &own)).0, "moves_most");
}

#[test]
fn a_start_wider_or_narrower_than_a_band_may_be_is_moved() {
    let (x, y) = bands();
    for shape in [BandShape::Lorentz, BandShape::Voigt] {
        for width in [5000.0, 1e-6] {
            let start = drawn(&[(120.0, width, Some(80.0))]);
            let own = FitSettingsOwned { start, shape, ..FitSettingsOwned::default() };
            let made = run_with("fit", &x, &y, &own).unwrap_or_else(|e| panic!("{shape:?}, {width}: {e}"));
            assert_eq!(made.findings.bands.len(), 1, "{shape:?}, {width}");
        }
    }
}
