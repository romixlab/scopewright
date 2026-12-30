//! What each step gives on made tables, and all of them after a fit.

use crate::made::{Bands, at, axis, figures, held, laser, near, notes, numbers, ran, ran_of, refusal, texts};
use eventfull_dataset::{Column, Role, Values};
use eventfull_step_module::tables::{DrawnBand, DrawnBandsOwned};
use eventfull_step_module::value;
use sw_raman::{AxisSettings, NamesSettings, RatioSettings, SiliconSettings, TubeRelation, TubesSettings};
use sw_steps::FitSettingsOwned;

/// D of half the area of G.
const HALF: Bands<'_> = Bands {
    places: &[(1350.0, 1.0), (1582.0, 0.5), (900.0, 1.0)],
    heights: &[(100.0, 3.0), (400.0, 16.0), (5.0, 1.0)],
    areas: &[(4000.0, 120.0), (8000.0, 320.0), (70.0, 9.0)],
};

/// A Lorentz band of this full width at half its height.
fn lorentz(x: f64, height: f64, centre: f64, width: f64) -> f64 {
    let u = (x - centre) / width;
    height / (1.0 + 4.0 * u * u)
}

/// The app's own fit gives its bands as a table, and this module takes it from there.
#[test]
fn the_bands_of_a_fit_get_their_names_and_their_ratio() {
    let x: Vec<f64> = (1150..1750).map(f64::from).collect();
    // a small wave stands for noise, so that the fit has errors to give
    let wave = |x: f64| 0.2 * (x * 1.9).sin();
    let y: Vec<f64> = x
        .iter()
        .map(|&x| 50.0 + lorentz(x, 100.0, 1350.0, 40.0) + lorentz(x, 320.0, 1582.0, 25.0) + wave(x))
        .collect();
    let columns = vec![
        Column::number("Shift", "1/cm").role(Role::Independent),
        Column::number("Signal", "V"),
    ];
    let spectrum = held(columns, vec![Values::Numbers(x), Values::Numbers(y)], None);
    let drawn = |place: f64, width: f64, height: f64| DrawnBand { place, width, height: Some(height) };
    let fit = FitSettingsOwned {
        start: DrawnBandsOwned {
            unit: "1/cm".into(),
            bands: vec![drawn(1345.0, 50.0, 80.0), drawn(1585.0, 30.0, 300.0)],
        },
        bands_table: true,
        ..FitSettingsOwned::default()
    };
    let fitted = ran_of(&sw_steps::built_in(), "fit", &spectrum, &[value(&fit).expect("it has bytes")]).expect("it runs");
    let bands = &fitted.tables[1].table;

    let named = ran("names", bands, &[laser(514.5)]).expect("it runs");
    assert_eq!(texts(&named, "Name"), ["D", "G"]);
    let ratio = ran("ratio", bands, &[laser(514.5)]).expect("it runs");
    near(numbers(&ratio, "D/G by height")[0], 100.0 / 320.0, 0.01);
    near(numbers(&ratio, "D/G by area")[0], 0.5, 0.02);
    assert!(numbers(&ratio, "D/G by area error")[0] > 0.0);
    // 2.4e-10 times 514.5 to the fourth power is 16.82
    near(numbers(&ratio, "Crystallite size")[0], 33.6, 1.5);
    let said = notes(&ratio);
    assert!(!said.contains("greatest it can be"), "the fit says how the errors go together: {said}");
}

#[test]
fn a_name_comes_with_why_and_what_else() {
    let made = ran("names", &at(&[1350.0, 1582.0, 700.0]), &[laser(514.5)]).expect("it runs");
    assert_eq!(texts(&made, "Name"), ["D", "G", ""]);
    let why = texts(&made, "Why this name");
    assert!(why[0].starts_with("Between 1325 and 1375 1/cm") && why[0].contains("doi:"), "{why:?}");
    assert_eq!(why[2], "");
    assert!(texts(&made, "What else it can be")[1].starts_with("D'"));
    assert!(notes(&made).contains("2 of 3 bands have a name"));
}

#[test]
fn an_unknown_laser_is_said_and_not_guessed() {
    let made = ran("names", &at(&[1350.0, 1582.0]), &[]).expect("it runs");
    assert!(notes(&made).contains("The laser is not known"));
    let made = ran("ratio", &HALF.table(None), &[]).expect("it runs");
    assert!(numbers(&made, "Crystallite size")[0].is_nan());
    assert!(notes(&made).contains("the formula needs the laser"));
    assert_eq!(figures(&made), ["D/G by height", "D/G by area"]);
}

#[test]
fn nanotubes_can_be_told() {
    let bands = at(&[160.0]);
    assert_eq!(texts(&ran("names", &bands, &[]).expect("it runs"), "Name"), [""]);
    let told = value(&NamesSettings { nanotubes: true }).expect("it has bytes");
    assert_eq!(texts(&ran("names", &bands, &[told]).expect("it runs"), "Name"), ["RBM"]);
}

/// The relative errors are 0.03 and 0.04; without a word on how they go together they add up.
#[test]
fn a_ratio_has_the_greatest_error_where_nothing_is_known_of_both() {
    let made = ran("ratio", &HALF.table(Some(500.0)), &[]).expect("it runs");
    assert_eq!((numbers(&made, "D at"), numbers(&made, "G at")), (vec![1350.0], vec![1582.0]));
    near(numbers(&made, "D/G by height")[0], 0.25, 1e-12);
    near(numbers(&made, "D/G by area")[0], 0.5, 1e-12);
    near(numbers(&made, "D/G by area error")[0], 0.5 * 0.07, 1e-12);
    // 2.4e-10 times 500 to the fourth power is 15
    near(numbers(&made, "Crystallite size")[0], 30.0, 1e-9);
    near(numbers(&made, "Crystallite size error")[0], 30.0 * 0.07, 1e-9);
    let said = notes(&made);
    assert!(said.contains("greatest it can be") && said.contains("The table says a laser of 500 nm"), "{said}");
    assert!(said.contains("doi:10.1063/1.2196057"), "{said}");
}

#[test]
fn the_laser_of_the_table_comes_before_the_setting() {
    let made = ran("ratio", &HALF.table(Some(500.0)), &[laser(600.0)]).expect("it runs");
    near(numbers(&made, "Crystallite size")[0], 30.0, 1e-9);
    assert!(notes(&made).contains("That of the table is used"));
}

#[test]
fn a_formula_outside_its_range_gives_its_reason() {
    // D lies near 1310 with this laser, so the band is chosen
    let chosen = value(&RatioSettings { d: Some(1350.0), g: None }).expect("it has bytes");
    let made = ran("ratio", &HALF.table(Some(785.0)), &[chosen]).expect("it runs");
    assert!(numbers(&made, "Crystallite size")[0].is_nan());
    assert!(notes(&made).contains("lasers of 457.9 to 647 nm"));
    let tubes = Bands { places: &[(1350.0, 1.0), (1582.0, 1.0), (170.0, 1.0)], ..HALF };
    let made = ran("ratio", &tubes.table(Some(500.0)), &[]).expect("it runs");
    assert!(numbers(&made, "Crystallite size")[0].is_nan());
    assert!(notes(&made).contains("not for nanotubes"));
}

/// The main G band of nanotubes at 1592 has a part at its side, nearer to the usual place of G.
#[test]
fn the_ratio_of_nanotubes_is_over_the_main_g_band_and_gives_no_size() {
    let tubes = Bands {
        places: &[(1350.0, 1.0), (1570.0, 1.0), (1592.0, 0.5)],
        heights: &[(100.0, 3.0), (800.0, 16.0), (1000.0, 20.0)],
        areas: &[(4000.0, 120.0), (6000.0, 200.0), (8000.0, 320.0)],
    };
    let made = ran("ratio", &tubes.table(Some(500.0)), &[]).expect("it runs");
    near(numbers(&made, "G at")[0], 1592.0, 1e-12);
    near(numbers(&made, "D/G by height")[0], 0.1, 1e-12);
    assert!(numbers(&made, "Crystallite size")[0].is_nan());
    assert!(notes(&made).contains("just below G"));
}

#[test]
fn the_bands_of_a_ratio_can_be_chosen() {
    let chosen = value(&RatioSettings { d: Some(895.0), g: None }).expect("it has bytes");
    let made = ran("ratio", &HALF.table(None), &[chosen]).expect("it runs");
    near(numbers(&made, "D/G by height")[0], 5.0 / 400.0, 1e-12);
    let none = value(&RatioSettings { d: Some(1000.0), g: None }).expect("it has bytes");
    let made = ran("ratio", &HALF.table(None), &[none]).expect("it runs");
    assert!(numbers(&made, "D/G by height")[0].is_nan());
    assert!(notes(&made).contains("No band is D"));
}

/// 248/1.55 is 160, and an error of 0.5 is one of 1.55 * 0.5 / 160.
#[test]
fn a_tube_has_a_diameter_in_the_range_of_the_relation() {
    let on_silicon = TubesSettings { relation: TubeRelation::OnSilicon, ..TubesSettings::default() };
    let given = [value(&on_silicon).expect("it has bytes")];
    let made = ran("tubes", &at(&[160.0, 350.0, 1582.0]), &given).expect("it runs");
    let diameters = numbers(&made, "Tube diameter");
    near(diameters[0], 1.55, 1e-9);
    near(numbers(&made, "Tube diameter error")[0], 1.55 * 0.5 / 160.0, 1e-9);
    assert!(diameters[1].is_nan() && diameters[2].is_nan(), "{diameters:?}");
    let about = texts(&made, "About the diameter");
    assert!(
        about[0].contains("oxidised silicon") && about[1].contains("thinner than the 0.9 to 3 nm"),
        "{about:?}"
    );
    assert_eq!(about[2], "");
    let said = notes(&made);
    assert!(said.contains("248/d") && said.contains("doi:10.1103/PhysRevB.65.085417"), "{said}");
    assert!(said.contains("the published relations give"), "{said}");
}

#[test]
fn a_table_without_an_rbm_has_no_diameter() {
    let made = ran("tubes", &at(&[1582.0]), &[]).expect("it runs");
    assert!(notes(&made).contains("so there is no diameter"));
}

#[test]
fn the_line_of_silicon_gives_the_offset_that_the_axis_step_takes_away() {
    let bands = at(&[303.0, 522.2, 1582.0]);
    let made = ran("silicon", &bands, &[]).expect("it runs");
    near(numbers(&made, "Offset")[0], 1.5, 1e-9);
    near(numbers(&made, "Offset error")[0], 0.5, 1e-12);
    assert_eq!(figures(&made), ["Silicon line", "Silicon offset"]);

    let untouched = ran("axis", &bands, &[]).expect("it runs");
    assert_eq!(numbers(&untouched, "Place"), [303.0, 522.2, 1582.0], "off until an offset is set");
    let offset = value(&AxisSettings { offset: Some(1.5) }).expect("it has bytes");
    let moved = ran("axis", &bands, &[offset]).expect("it runs");
    near(numbers(&moved, "Place")[1], 520.7, 1e-9);
}

#[test]
fn an_axis_without_silicon_says_that_nothing_is_known() {
    let near_only = value(&SiliconSettings { reach: 1.0, ..SiliconSettings::default() }).expect("it has bytes");
    let made = ran("silicon", &at(&[522.2]), &[near_only]).expect("it runs");
    assert!(numbers(&made, "Offset")[0].is_nan());
    assert!(notes(&made).contains("nothing is known of the axis"));
}

/// 1/500 nm is 20000 1/cm and 1/625 nm is 16000 1/cm.
#[test]
fn wavelengths_become_shifts_and_back() {
    let made = ran("convert", &axis("Wavelength", "nm", &[500.0, 625.0], Some(500.0)), &[]).expect("it runs");
    let shifts = numbers(&made, "Raman shift");
    near(shifts[0], 0.0, 1e-9);
    near(shifts[1], 4000.0, 1e-9);
    let back = ran("convert", &axis("Raman shift", "1/cm", &shifts, None), &[laser(500.0)]).expect("it runs");
    near(numbers(&back, "Wavelength")[1], 625.0, 1e-9);
}

#[test]
fn what_cannot_be_worked_on_is_refused_with_the_reason() {
    let wavelengths = axis("Wavelength", "nm", &[500.0], None);
    assert!(refusal(ran("convert", &wavelengths, &[])).contains("Set it here"));
    assert!(refusal(ran("names", &wavelengths, &[])).contains("Turn wavelengths into shifts first"));
    assert!(refusal(ran("convert", &axis("Time", "s", &[1.0], Some(500.0)), &[])).contains("another"));
    assert!(refusal(ran("axis", &at(&[1.0]), &[value(&AxisSettings { offset: Some(500.0) }).expect("bytes")])).contains("offset"));
    assert!(refusal(ran("names", &at(&[1.0]), &[laser(50.0)])).contains("200 to 2000 nm"));
}
