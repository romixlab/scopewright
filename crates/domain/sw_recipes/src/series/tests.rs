//! Bands of several tables matched, and the summary of them, on numbers made up by hand.

use super::marks::MarksFound;
use super::ratios::with_names;
use super::sample::{About, BandAt, BandFound, Correlations, FigureFound, LimitFound, Note, Sample};
use super::series_paths;
use super::summary::{NOTES, RATIOS_TO, Summary, TABLE, TOLERANCE, summary};
use crate::found::BandUnits;
use eventfull_dataset::{Condition, ConditionValue, Conditions, Role, TableSource as _, Unit, Values};
use sw_data_api::{RecipeBandAskedOwned, RecipeMatchingOwned};
use sw_items::recipe::{RecipeBandOwned, RecipeMeasure};
use sw_step_tries::said;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Index, Ppm};

const STEP: Index<Item, u16> = Index::new(1);

fn measure(value: f64, error: f64) -> RecipeMeasure {
    RecipeMeasure { value, error: Some(error) }
}

/// The band `band` of [STEP] with its place, its height and its area, each with its error; it is 40 wide.
fn band(band: u16, place: f64, height: (f64, f64), area: (f64, f64)) -> BandFound {
    BandFound {
        at: BandAt { step: STEP, band: Index::new(band) },
        units: BandUnits { across: Unit::from("mm"), up: Unit::from("V") },
        band: RecipeBandOwned {
            says_name: said("Band"),
            says_across: said("x"),
            says_of: said("y"),
            place: measure(place, 0.5),
            width: measure(40.0, 1.0),
            height: measure(height.0, height.1),
            area: measure(area.0, area.1),
        },
    }
}

fn sample(table: &str, temperature: f64, bands: Vec<BandFound>) -> Sample {
    let conditions = vec![
        Condition::number("temperature", temperature, "K"),
        Condition::text("laser", "green"),
    ];
    Sample {
        table: format!("data/series/{table}"),
        conditions: Some(Conditions::new(conditions).expect("two conditions")),
        bands,
        ..Sample::default()
    }
}

/// Three tables: the second lacks the band at 1580, and the third has both a little off.
fn three() -> Vec<Sample> {
    vec![
        sample(
            "a",
            300.0,
            vec![
                band(0, 1350.0, (30.0, 3.0), (300.0, 30.0)),
                band(1, 1580.0, (60.0, 8.0), (400.0, 20.0)),
            ],
        ),
        sample("b", 400.0, vec![band(0, 1352.0, (10.0, 1.0), (100.0, 10.0))]),
        sample(
            "c",
            500.0,
            vec![
                band(0, 1349.0, (20.0, 2.0), (200.0, 20.0)),
                band(1, 1583.0, (40.0, 4.0), (100.0, 10.0)),
            ],
        ),
    ]
}

fn asked(bands: &[(&str, f64)], tolerance: Option<f64>, ratios_to: Option<f64>) -> RecipeMatchingOwned {
    let bands = bands.iter().map(|(name, place)| RecipeBandAskedOwned { name: said(name), place: *place }).collect();
    RecipeMatchingOwned { bands: MaxLen::new(bands).expect("few"), tolerance, ratios_to }
}

fn made(samples: &[Sample], how: &RecipeMatchingOwned) -> Summary {
    summary(samples, how).expect("a summary")
}

fn names(made: &Summary) -> Vec<&str> {
    made.table.columns().iter().map(|column| column.name.as_str()).collect()
}

/// The numbers of the column `name`, `None` where one is missing.
fn numbers(made: &Summary, name: &str) -> Vec<Option<f64>> {
    let at = made.table.columns().find(name).unwrap_or_else(|_| panic!("{name} is none of {:?}", names(made)));
    let numbers = made.table.cells(at).expect("the cells").numbers().expect("numbers");
    numbers.iter().map(|number| Some(*number).filter(|number| !number.is_nan())).collect()
}

fn texts(made: &Summary, name: &str) -> Vec<Option<String>> {
    let at = made.table.columns().find(name).expect("the column");
    let Values::Texts(texts) = made.table.cells(at).expect("the cells") else {
        panic!("{name} has texts")
    };
    texts.iter().map(|text| text.as_deref().map(str::to_owned)).collect()
}

fn near(got: &[Option<f64>], want: &[Option<f64>]) {
    let is_near = |(got, want): (&Option<f64>, &Option<f64>)| match (got, want) {
        (Some(got), Some(want)) => (got - want).abs() < 1e-9,
        (got, want) => got == want,
    };
    assert!(got.len() == want.len() && got.iter().zip(want).all(is_near), "{got:?} is not {want:?}");
}

#[test]
fn a_band_that_a_table_lacks_is_missing_and_never_0() {
    let made = made(&three(), &asked(&[("D", 1350.0), ("G", 1580.0)], Some(10.0), None));
    near(&numbers(&made, "D, place"), &[Some(1350.0), Some(1352.0), Some(1349.0)]);
    near(&numbers(&made, "G, height"), &[Some(60.0), None, Some(40.0)]);
    near(&numbers(&made, "G, height error"), &[Some(8.0), None, Some(4.0)]);
    near(&numbers(&made, "G, area"), &[Some(400.0), None, Some(100.0)]);
    let columns = made.table.columns();
    let error = columns.get(columns.find("G, area error").expect("the error")).expect("a column");
    assert_eq!(error.role, Role::ErrorOf("G, area".to_owned()));
    assert_eq!(error.unit, Unit::from("V·mm"));
}

/// The tables of [three], the band at 1580 found by a step of its own.
fn three_of_two_steps() -> Vec<Sample> {
    let mut samples = three();
    for found in samples.iter_mut().flat_map(|sample| sample.bands.iter_mut().skip(1)) {
        found.at = BandAt { step: Index::new(2), band: Index::new(0) };
    }
    samples
}

/// As in a result that an earlier version stored: it has no pairs of bands.
#[test]
fn a_ratio_of_bands_fitted_together_has_no_error_where_nothing_is_told_of_them() {
    let made = made(&three(), &asked(&[("D", 1350.0), ("G", 1580.0)], Some(10.0), Some(1580.0)));
    near(&numbers(&made, "D over G, height"), &[Some(0.5), None, Some(0.5)]);
    near(&numbers(&made, "D over G, height error"), &[None, None, None]);
    near(&numbers(&made, "D over G, area"), &[Some(0.75), None, Some(2.0)]);
    near(&numbers(&made, "D over G, area error"), &[None, None, None]);
    let notes = texts(&made, NOTES);
    let says_why = |note: &Option<String>| note.as_deref().is_some_and(|note| note.matches("fitted together").count() == 1);
    assert_eq!(
        notes.iter().map(says_why).collect::<Vec<_>>(),
        [true, false, true],
        "once in each row with a ratio: {notes:?}"
    );
    assert_eq!(made.has_notes, [true, false, true]);
    assert!(made.told.iter().any(|told| told.contains("fitted together")), "{:?}", made.told);
    assert!(!made.told.iter().any(|told| told.contains("independent")), "{:?}", made.told);
}

/// Tells how the errors of the first two bands of [STEP] correlate in `sample`.
fn correlate(sample: &mut Sample, heights: Option<f64>, areas: Option<f64>) {
    let pair = [0, 1].map(|band| BandAt { step: STEP, band: Index::new(band) });
    sample.correlations.insert(pair, Correlations { heights, areas });
}

/// The error of `ratio` of two numbers with these shares of error that correlate so.
fn error_of(ratio: f64, [a, b]: [f64; 2], correlation: f64) -> Option<f64> {
    Some(ratio * (a * a + b * b - 2.0 * correlation * a * b).sqrt())
}

#[test]
fn a_ratio_of_bands_fitted_together_has_the_error_that_their_correlation_gives() {
    let mut samples = three();
    correlate(&mut samples[0], Some(-0.5), Some(0.8));
    correlate(&mut samples[2], Some(0.8), Some(-0.5));
    let how = asked(&[("D", 1350.0), ("G", 1580.0)], Some(10.0), Some(1580.0));
    let first = made(&samples, &how);
    near(&numbers(&first, "D over G, height"), &[Some(0.5), None, Some(0.5)]);
    let heights = [error_of(0.5, [0.1, 8.0 / 60.0], -0.5), None, error_of(0.5, [0.1, 0.1], 0.8)];
    near(&numbers(&first, "D over G, height error"), &heights);
    near(&numbers(&first, "D over G, area"), &[Some(0.75), None, Some(2.0)]);
    let areas = [error_of(0.75, [0.1, 0.05], 0.8), None, error_of(2.0, [0.1, 0.1], -0.5)];
    near(&numbers(&first, "D over G, area error"), &areas);
    assert_eq!(texts(&first, NOTES), [None, None, None], "each ratio has its error");
    assert!(
        !first.told.iter().any(|told| told.contains("fitted together") || told.contains("independent")),
        "{:?}",
        first.told
    );

    // the same pair the other way round
    let turned = made(&samples, &asked(&[("D", 1350.0), ("G", 1580.0)], Some(10.0), Some(1350.0)));
    let heights = [error_of(2.0, [0.1, 8.0 / 60.0], -0.5), None, error_of(2.0, [0.1, 0.1], 0.8)];
    near(&numbers(&turned, "G over D, height error"), &heights);
}

#[test]
fn a_correlation_known_of_the_areas_alone_gives_no_error_to_the_heights() {
    let mut samples = three();
    correlate(&mut samples[0], None, Some(0.8));
    let made = made(&samples[..1], &asked(&[("D", 1350.0), ("G", 1580.0)], Some(10.0), Some(1580.0)));
    near(&numbers(&made, "D over G, area error"), &[error_of(0.75, [0.1, 0.05], 0.8)]);
    near(&numbers(&made, "D over G, height error"), &[None]);
    assert!(texts(&made, NOTES)[0].as_deref().is_some_and(|note| note.contains("fitted together")));
}

/// The two numbers rise and fall as one, so their ratio is exact.
#[test]
fn an_error_that_rounding_would_take_below_0_is_0() {
    let (a, b) = ((8.7, 1.566), (4.7, 0.846));
    let share = [a.1 / a.0, b.1 / b.0];
    assert!(error_of(a.0 / b.0, share, 1.0).is_some_and(f64::is_nan), "taken as it is written, there is no root");
    let mut samples = vec![sample("a", 300.0, vec![band(0, 1350.0, a, a), band(1, 1580.0, b, b)])];
    correlate(&mut samples[0], Some(1.0), Some(1.0));
    let made = made(&samples, &asked(&[("D", 1350.0), ("G", 1580.0)], Some(10.0), Some(1580.0)));
    near(&numbers(&made, "D over G, height error"), &[Some(0.0)]);
    near(&numbers(&made, "D over G, area error"), &[Some(0.0)]);
    assert_eq!(texts(&made, NOTES), [None]);
}

/// [three], its bands named and with the ratio of their areas as the step itself gives it.
fn three_with_ratios() -> Vec<Sample> {
    let mut samples = three();
    for sample in &mut samples {
        for (found, name) in sample.bands.iter_mut().zip(["Band 1", "Band 2"]) {
            found.band.says_name = said(name);
        }
    }
    let areas = |[a, b]: [f64; 2], ratio| RecipeMeasure { value: ratio, error: error_of(ratio, [a, b], 0.1) };
    samples[0].figures.push(ratio("Area of band 1 over band 2", areas([0.1, 0.05], 0.75)));
    samples[2].figures.push(ratio("Area of band 1 over band 2", areas([0.1, 0.1], 2.0)));
    samples[2].figures.push(ratio("Area of band 2 over band 1", areas([0.1, 0.1], 0.5)));
    samples
}

/// The figure `name` of [STEP], a number without a unit.
fn ratio(name: &str, number: RecipeMeasure) -> FigureFound {
    FigureFound {
        step: STEP,
        name: name.to_owned(),
        about: About::All,
        unit: Unit::none(),
        number,
    }
}

/// [three_with_ratios] with the correlations that the errors of its ratios are of.
fn three_correlated() -> Vec<Sample> {
    let mut samples = three_with_ratios();
    correlate(&mut samples[0], Some(0.1), Some(0.1));
    correlate(&mut samples[2], Some(0.1), Some(0.1));
    samples
}

/// The bands of [three] by the names D and G, with ratios to the one at `ratios_to`.
fn d_and_g(ratios_to: Option<f64>) -> RecipeMatchingOwned {
    asked(&[("D", 1350.0), ("G", 1580.0)], Some(10.0), ratios_to)
}

/// The names of the columns with a figure of the step about areas.
fn areas_of_the_step(made: &Summary) -> Vec<&str> {
    names(made)
        .into_iter()
        .filter(|name| name.starts_with("Area of ") && !name.ends_with(" error"))
        .collect()
}

#[test]
fn a_ratio_that_the_step_gives_too_stands_once_either_way_round() {
    let samples = three_correlated();
    for (to, name, ratios) in [
        (1580.0, "D over G, area", [0.75, 2.0]),
        (1350.0, "G over D, area", [1.0 / 0.75, 0.5]),
    ] {
        let once = made(&samples, &d_and_g(Some(to)));
        assert_eq!(areas_of_the_step(&once), [""; 0], "{name} says it");
        near(&numbers(&once, name), &[Some(ratios[0]), None, Some(ratios[1])]);
    }
}

#[test]
fn a_figure_of_the_step_calls_the_bands_by_their_names() {
    let samples = three_correlated();
    let named = made(&samples, &d_and_g(None));
    assert_eq!(areas_of_the_step(&named), ["Area of D over G", "Area of G over D"]);
    near(&numbers(&named, "Area of D over G"), &[Some(0.75), None, Some(2.0)]);
    // a band that was not asked for has no name
    let one = made(&samples, &asked(&[("G", 1580.0)], Some(10.0), None));
    assert_eq!(areas_of_the_step(&one), ["Area of band 1 over G", "Area of G over band 1"]);
    let unnamed = made(&samples, &asked(&[], None, None));
    assert_eq!(areas_of_the_step(&unnamed), ["Area of band 1 over band 2", "Area of band 2 over band 1"]);
}

#[test]
fn a_ratio_of_other_bands_or_of_another_number_stays_though_it_is_equal() {
    let mut samples = three_correlated();
    let mut middle = band(2, 1450.0, (30.0, 3.0), (300.0, 30.0));
    middle.band.says_name = said("Band 3");
    samples[0].bands.push(middle);
    // the areas of D and of the middle band are equal, and so are these to the ratio of the areas of D and G or its inverse
    let equal = samples[0].figures[0].number;
    let turned = RecipeMeasure { value: 1.0 / 0.75, error: error_of(1.0 / 0.75, [0.1, 0.05], 0.1) };
    samples[0].figures = vec![
        ratio("Area of band 3 over band 2", equal),
        ratio("Area of band 2 over band 3", turned),
        ratio("Height of band 2 over band 1", turned),
        ratio("Width of band 2 over band 1", turned),
    ];
    let made = made(&samples[..1], &d_and_g(Some(1580.0)));
    for name in [
        "Area of band 3 over G",
        "Area of G over band 3",
        "Height of G over D",
        "Width of G over D",
    ] {
        assert!(names(&made).contains(&name), "{name} is none of {:?}", names(&made));
    }
}

#[test]
fn a_ratio_of_the_step_with_another_error_stays() {
    for (name, value) in [("Area of band 1 over band 2", 0.75), ("Area of band 2 over band 1", 1.0 / 0.75)] {
        let mut samples = three_correlated();
        samples[0].figures = vec![ratio(name, measure(value, 0.2))];
        let made = made(&samples[..1], &d_and_g(Some(1580.0)));
        assert_eq!(areas_of_the_step(&made).len(), 1, "{:?}", names(&made));
    }
}

#[test]
fn the_ratio_of_the_step_stays_where_it_alone_has_an_error() {
    let mut samples = three_with_ratios();
    correlate(&mut samples[0], Some(0.1), Some(0.1));
    let made = made(&samples, &d_and_g(Some(1580.0)));
    let errors = [error_of(0.75, [0.1, 0.05], 0.1), None, error_of(2.0, [0.1, 0.1], 0.1)];
    near(&numbers(&made, "Area of D over G error"), &errors);
    near(&numbers(&made, "Area of G over D"), &[None, None, Some(0.5)]);
    let areas = numbers(&made, "D over G, area error");
    assert!(areas[0].is_some() && areas[2].is_none(), "{areas:?}");
}

#[test]
fn only_a_band_told_by_its_number_gets_a_name() {
    let named = |name: &str| with_names(name, |band| band.ends_with(" 1").then(|| "D".to_owned()));
    for (name, want) in [
        ("Band 1 over band 2 and band 1", "D over band 2 and D"),
        ("Share of band 12", "Share of band 12"),
        ("Sideband 1", "Sideband 1"),
        ("Height in a band 1.5 mm wide", "Height in a band 1.5 mm wide"),
        ("Größe von band 1, µ", "Größe von D, µ"),
        ("Loss in the band", "Loss in the band"),
    ] {
        assert_eq!(named(name), want);
    }
}

#[test]
fn ratios_carry_the_errors_of_both_bands() {
    let made = made(&three_of_two_steps(), &asked(&[("D", 1350.0), ("G", 1580.0)], Some(10.0), Some(1580.0)));
    // 30/60 with 3/30 = 0.1 and 8/60 = 0.1333: 0.5 * sqrt(0.01 + 0.017778) = 0.5 / 6
    near(&numbers(&made, "D over G, height"), &[Some(0.5), None, Some(0.5)]);
    near(&numbers(&made, "D over G, height error"), &[Some(0.5 / 6.0), None, Some(0.5 * 0.02_f64.sqrt())]);
    // 300/400 with 0.1 and 0.05; 200/100 with 0.1 and 0.1
    near(&numbers(&made, "D over G, area"), &[Some(0.75), None, Some(2.0)]);
    near(
        &numbers(&made, "D over G, area error"),
        &[Some(0.75 * 0.0125_f64.sqrt()), None, Some(2.0 * 0.02_f64.sqrt())],
    );
    assert_eq!(texts(&made, NOTES), [None, None, None], "each ratio has its error");
    assert_eq!(made.table.conditions().get(RATIOS_TO), Some(&ConditionValue::Text("G".to_owned())));
    assert!(!names(&made).iter().any(|name| name.starts_with("G over")), "{:?}", names(&made));
}

#[test]
fn a_ratio_to_nothing_or_without_an_error_is_missing() {
    let mut samples = three_of_two_steps();
    samples[0].bands[1].band.height = RecipeMeasure { value: 60.0, error: None };
    samples[2].bands[1].band.height = measure(0.0, 1.0);
    let made = made(&samples, &asked(&[("D", 1350.0), ("G", 1580.0)], Some(10.0), Some(1580.0)));
    near(&numbers(&made, "D over G, height"), &[Some(0.5), None, None]);
    near(&numbers(&made, "D over G, height error"), &[None, None, None]);
    let why = "A ratio has no error where one of its two bands has none.".to_owned();
    assert_eq!(texts(&made, NOTES), [Some(why), None, None], "no ratio, nothing to explain");
}

#[test]
fn bands_nobody_named_are_matched_by_place() {
    let made = made(&three(), &asked(&[], None, None));
    // half of the median width, 40 mm
    let tolerance = ConditionValue::Number { value: 20.0, unit: Unit::from("mm") };
    assert_eq!(made.table.conditions().get(TOLERANCE), Some(&tolerance));
    // the means of 1350, 1352 and 1349, and of 1580 and 1583
    near(&numbers(&made, "Band at 1350 mm, height"), &[Some(30.0), Some(10.0), Some(20.0)]);
    near(&numbers(&made, "Band at 1582 mm, height"), &[Some(60.0), None, Some(40.0)]);
}

#[test]
fn a_smaller_tolerance_keeps_bands_apart() {
    let made = made(&three(), &asked(&[], Some(1.0), None));
    let places = names(&made).into_iter().filter(|name| name.ends_with(", place")).count();
    assert_eq!(places, 4, "{:?}", names(&made));
    let heights = numbers(&made, "Band at 1352 mm, height");
    near(&heights, &[None, Some(10.0), None]);
}

#[test]
fn a_band_asked_for_that_none_has_keeps_its_columns_empty() {
    let made = made(&three(), &asked(&[("2D", 2700.0), ("G", 1580.0)], Some(10.0), None));
    near(&numbers(&made, "2D, height"), &[None, None, None]);
    assert!(names(&made).iter().position(|name| *name == "2D, place") < names(&made).iter().position(|name| *name == "G, place"));
    assert!(made.told.iter().any(|told| told.starts_with("3 bands at other places")), "{:?}", made.told);
}

#[test]
fn only_conditions_that_differ_have_a_column() {
    let mut samples = three();
    samples[2].conditions = None;
    let made = made(&samples, &asked(&[], None, None));
    near(&numbers(&made, "temperature"), &[Some(300.0), Some(400.0), None]);
    assert!(!names(&made).contains(&"laser"));
    assert_eq!(made.table.conditions().get("laser"), Some(&ConditionValue::Text("green".to_owned())));
}

#[test]
fn a_failed_table_has_its_row_with_the_reason() {
    let mut samples = three();
    samples[1] = Sample::failed("data/series/b", None, &sw_data_api::RecipesErrorOwned::TooLarge);
    let made = made(&samples, &asked(&[], None, None));
    assert_eq!(texts(&made, TABLE), ["a", "b", "c"].map(|name| Some(name.to_owned())));
    let notes = texts(&made, NOTES);
    assert_eq!(notes, [None, Some("Failed: the table is larger than a recipe takes.".to_owned()), None]);
    assert_eq!(made.has_notes, [false, true, false]);
}

#[test]
fn a_doubt_is_told_of_the_band_as_the_summary_calls_it() {
    let mut samples = three();
    let about = About::Band(BandAt { step: STEP, band: Index::new(1) });
    samples[0].notes.push(Note {
        by: "Fit".to_owned(),
        about,
        text: "It did not converge".to_owned(),
    });
    let made = made(&samples, &asked(&[("G", 1580.0)], Some(10.0), None));
    assert_eq!(texts(&made, NOTES)[0].as_deref(), Some("Fit, G: It did not converge."));
}

/// `count` marks of [STEP], each one of `kinds`.
fn marks(kinds: &[&str], count: u32) -> MarksFound {
    MarksFound {
        step: STEP,
        label: "Take spikes away".to_owned(),
        kinds: kinds.iter().map(|kind| (*kind).to_owned()).collect(),
        count: Count::new(count),
    }
}

#[test]
fn marks_are_counted_and_the_summary_says_where_each_of_them_is() {
    let mut samples = three();
    samples[0].marks.push(marks(&["Spike"], 12));
    samples[1].marks.push(marks(&[], 0));
    let first = made(&samples, &asked(&[], None, None));
    near(&numbers(&first, "Spike, count"), &[Some(12.0), Some(0.0), None]);
    assert!(first.told.iter().any(|told| told.contains("in the result of its table")), "{:?}", first.told);
    samples[1].marks = vec![marks(&["Dip"], 3)];
    let mixed = made(&samples, &asked(&[], None, None));
    near(&numbers(&mixed, "Take spikes away, count"), &[Some(12.0), Some(3.0), None]);
    let none = made(&three(), &asked(&[], None, None));
    assert!(!names(&none).iter().any(|name| name.ends_with(", count")), "{:?}", names(&none));
}

#[test]
fn the_notes_stand_beside_the_name_of_the_table() {
    let made = made(&three(), &asked(&[], None, None));
    assert_eq!(names(&made)[..3], [TABLE, NOTES, "temperature"]);
}

#[test]
fn a_limit_has_a_column_of_its_own_and_is_no_value() {
    let mut samples = three();
    samples[1].limits.push(LimitFound {
        step: STEP,
        name: "Height at 1580 mm".to_owned(),
        about: About::All,
        unit: Unit::from("V"),
        at_most: 2.5,
        confidence: Ppm::new(950_000),
    });
    let made = made(&samples, &asked(&[("G", 1580.0)], Some(10.0), None));
    near(&numbers(&made, "Height at 1580 mm, at most (95 %)"), &[None, Some(2.5), None]);
    near(&numbers(&made, "G, height"), &[Some(60.0), None, Some(40.0)]);
}

#[test]
fn a_figure_that_names_bands_by_number_is_left_out_where_the_order_is_another() {
    let mut samples = three();
    // the only band of the second table is the one at 1580: its band 1 is band 2 of the first
    samples[1].bands = vec![band(0, 1581.0, (10.0, 1.0), (100.0, 10.0))];
    for (at, value) in [1.0, 2.0, 3.0].into_iter().enumerate() {
        samples[at].figures.push(FigureFound {
            step: STEP,
            name: "Share of band 1".to_owned(),
            about: About::All,
            unit: Unit::none(),
            number: measure(value, 0.1),
        });
    }
    let made = made(&samples, &asked(&[], None, None));
    near(&numbers(&made, "Share of band 1"), &[Some(1.0), None, Some(3.0)]);
    assert!(texts(&made, NOTES)[1].as_deref().is_some_and(|note| note.contains("another order")));
}

#[test]
fn places_in_another_unit_are_the_same_place() {
    let mut samples = three();
    let mut other = band(0, 1.350, (30.0, 3.0), (0.3, 0.03));
    other.units.across = Unit::from("m");
    other.band.width = measure(0.04, 0.001);
    samples[1].bands = vec![other];
    let made = made(&samples, &asked(&[("D", 1350.0)], Some(10.0), None));
    near(&numbers(&made, "D, place"), &[Some(1350.0), Some(1350.0), Some(1349.0)]);
    near(&numbers(&made, "D, area"), &[Some(300.0), Some(300.0), Some(200.0)]);
}

#[test]
fn tables_of_one_name_get_a_number_in_the_folder_of_the_results() {
    let tables = ["data/one/scan", "data/two/scan", "data/two/other"];
    let paths = series_paths("data/all", Some("data/each"), tables);
    assert_eq!(paths, ["data/all", "data/each/scan", "data/each/scan 2", "data/each/other"]);
    assert_eq!(series_paths("data/all", None, tables), ["data/all"]);
}
