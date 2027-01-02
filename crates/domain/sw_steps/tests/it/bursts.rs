//! The decay of made bursts and their groups.

use crate::made::{described, figure, goes_in, near, noise, notes, numbers, refused_field, run_on, unfit_reason};
use eventfull_dataset::{Cell, Column, ColumnIndex, Columns, Conditions, HeldTable, Role, Values};
use eventfull_step_module::value;
use exact_units::Count;
use sw_step_run::{GoesIn, Made, StepError};
use sw_steps::{DecaySettings, GroupsBy, GroupsSettings};

/// The distance from a sample to the next, in seconds.
const STEP: f64 = 1e-5;

/// A table of columns of numbers, each with its name and unit, the first one set.
fn table(columns: &[(&str, &str, Vec<f64>)]) -> HeldTable {
    let role = |at: usize| if at == 0 { Role::Independent } else { Role::Measured };
    let described = columns.iter().enumerate().map(|(at, (name, unit, _))| Column::number(name, unit).role(role(at)));
    let cells = columns.iter().map(|(_, _, values)| Values::Numbers(values.clone())).collect();
    HeldTable::new(Columns::new(described.collect()).expect("columns"), Conditions::default(), cells).expect("a table")
}

/// A signal of so many samples with bursts, each from a sample on with a height, a decay time and a frequency.
fn signal(samples: u32, bursts: &[(u32, f64, f64, f64)]) -> HeldTable {
    let times: Vec<f64> = (0..samples).map(|at| f64::from(at) * STEP).collect();
    let values = times.iter().zip(noise(times.len())).map(|(t, noise)| {
        let of = |(from, height, tau, frequency): &(u32, f64, f64, f64)| {
            let since = t - f64::from(*from) * STEP;
            if since < -STEP / 2.0 {
                return 0.0;
            }
            height * (-since / tau).exp() * (core::f64::consts::TAU * frequency * since).cos()
        };
        0.2 + 0.005 * noise + bursts.iter().map(of).sum::<f64>()
    });
    let values = values.collect();
    table(&[("Time", "s", times), ("Signal", "V", values)])
}

/// The table of where bursts are, from a sample each to another.
fn places(spans: &[(u32, u32)]) -> HeldTable {
    let time = |sample: u32| (f64::from(sample) - 0.5) * STEP;
    let (starts, ends) = spans.iter().map(|(from, to)| (time(*from), time(*to))).unzip();
    table(&[("Start", "s", starts), ("End", "s", ends)])
}

fn decay(curve: &HeldTable, bursts: Option<&HeldTable>, own: DecaySettings) -> Result<Made, StepError> {
    let mut goes = vec![goes_in(curve)];
    goes.extend(bursts.map(|bursts| GoesIn { input: 1, ..goes_in(bursts) }));
    run_on("decay", &goes, &[value(&own).expect("it has bytes")])
}

/// The column called `name` of the first table that came out.
fn column(made: &Made, name: &str) -> Vec<f64> {
    let at = described(made, 0)
        .iter()
        .position(|(own, _)| own == name)
        .unwrap_or_else(|| panic!("no column {name}"));
    numbers(made, 0, at as u32)
}

/// The reasons why bursts have no decay.
fn reasons(made: &Made) -> Vec<Option<String>> {
    let at = described(made, 0).iter().position(|(own, _)| own == "No decay").expect("the column");
    let cells = made.tables[0].table.cells(ColumnIndex::new(at as u32)).expect("the column");
    let text = |row| match cells.get(row) {
        Some(Cell::Text(why)) => Some(why.to_owned()),
        _ => None,
    };
    (0..cells.len()).map(text).collect()
}

#[test]
fn each_burst_has_its_decay_its_ring_and_its_spacing() {
    let curve = signal(9000, &[(1000, 1.0, 2e-3, 5000.0), (4000, 0.5, 1e-3, 8000.0), (8000, 0.0, 1.0, 1.0)]);
    let made = decay(&curve, Some(&places(&[(1000, 2500), (4000, 5000), (8000, 8500)])), DecaySettings::default()).expect("bursts");
    let tau = column(&made, "Decay");
    near(tau[0], 2e-3, 6e-5);
    near(tau[1], 1e-3, 5e-5);
    assert!(tau[2].is_nan(), "noise alone has no decay: {tau:?}");
    assert!(column(&made, "Decay error")[0] < 1e-4);
    let frequency = column(&made, "Frequency");
    near(frequency[0], 5000.0, 30.0);
    near(frequency[1], 8000.0, 60.0);
    let spacing = column(&made, "Spacing");
    near(spacing[0], 0.03, 1e-9);
    near(spacing[1], 0.03, 1e-9);
    near(spacing[2], 0.04, 1e-9);
    near(column(&made, "Peak")[0], 1.0, 0.02);
    // the integral of a squared ring: half its height squared times half its time
    near(column(&made, "Energy")[0], 0.5e-3, 3e-5);
    let why = reasons(&made);
    assert_eq!((&why[0], &why[1]), (&None, &None));
    assert!(why[2].is_some());
    assert!(notes(&made).contains("1 of 3 bursts without a decay"), "{}", notes(&made));
    let units = described(&made, 0);
    for (name, unit) in [("Energy", "V²·s"), ("Decay", "s"), ("Frequency", "Hz"), ("Fit quality", "")] {
        assert!(units.contains(&(name.to_owned(), unit.to_owned())), "{name} in {unit}: {units:?}");
    }
}

#[test]
fn a_curve_alone_is_one_burst_with_its_figures() {
    let curve = signal(1500, &[(0, 1.0, 3e-3, 5000.0)]);
    let made = decay(&curve, None, DecaySettings { shape: true, ..DecaySettings::default() }).expect("a burst");
    let (tau, error, unit) = figure(&made, "Decay");
    near(tau, 3e-3, 3e-4);
    assert!(error.is_some());
    assert_eq!(unit, "s");
    near(column(&made, "Peak")[0], 1.0, 0.03);
    near(column(&made, "Energy")[0], 0.75e-3, 3e-5);
    near(column(&made, "Frequency")[0], 5000.0, 30.0);
    near(column(&made, "Shape 1")[0], 1.0, 1e-9);
    assert!(column(&made, "Shape 8")[0] < 0.5);
    assert!(column(&made, "Spacing")[0].is_nan());
}

#[test]
fn no_burst_is_an_empty_table_and_a_note() {
    let made = decay(&signal(500, &[]), Some(&places(&[])), DecaySettings::default()).expect("no bursts");
    assert!(column(&made, "Decay").is_empty());
    assert!(notes(&made).contains("no rows"), "{}", notes(&made));
}

#[test]
fn a_burst_beside_the_curve_says_so() {
    let made = decay(&signal(500, &[]), Some(&places(&[(900, 950), (40, 30)])), DecaySettings::default()).expect("rows");
    assert!(reasons(&made).iter().all(|why| why.as_deref() == Some("no rows of the curve in it")));
}

#[test]
fn uneven_places_and_other_units_are_refused() {
    let uneven = table(&[("Time", "s", vec![0.0, 1.0, 5.0, 6.0]), ("Signal", "V", vec![1.0; 4])]);
    assert!(unfit_reason(decay(&uneven, None, DecaySettings::default())).contains("even places"));
    let other = table(&[("Start", "ms", vec![1.0]), ("End", "ms", vec![2.0])]);
    assert!(unfit_reason(decay(&signal(500, &[]), Some(&other), DecaySettings::default())).contains("\"ms\""));
}

/// The groups of a table whose columns have the names and values given.
fn groups(columns: &[(&str, &str, Vec<f64>)], own: GroupsSettings) -> Result<Made, StepError> {
    let table = table(columns);
    let names = ["Length", "Peak", "Energy", "Decay", "Frequency", "Spacing"];
    let need = |name: &str| names.iter().position(|own| *own == name).expect("a name") as u16;
    let places = columns.iter().zip(0_u32..).map(|((name, ..), at)| (ColumnIndex::new(at), need(name)));
    let goes = GoesIn { columns: places.collect(), ..goes_in(&table) };
    run_on("groups", &[goes], &[value(&own).expect("it has bytes")])
}

/// Lengths that overlap, and decay times of two kinds in turn, each with a little noise.
fn two_kinds() -> [(&'static str, &'static str, Vec<f64>); 2] {
    let rough = noise(80);
    let length = rough[..40].iter().map(|noise| 0.02 * (1.0 + 0.2 * noise)).collect();
    let decay = rough[40..]
        .iter()
        .enumerate()
        .map(|(at, noise)| (1.0 + (at % 2) as f64) * 1e-3 * (1.0 + 0.05 * noise));
    [("Length", "s", length), ("Decay", "s", decay.collect())]
}

fn by_length_and_decay() -> GroupsSettings {
    GroupsSettings {
        peak: false,
        energy: false,
        decay: true,
        ..GroupsSettings::default()
    }
}

#[test]
fn two_kinds_that_overlap_in_length_are_two_groups() {
    let made = groups(&two_kinds(), by_length_and_decay()).expect("groups");
    let expected: Vec<f64> = (0..40).map(|at| f64::from(at % 2 + 1)).collect();
    assert_eq!(numbers(&made, 0, 0), expected);
    assert!(numbers(&made, 0, 1).iter().all(|distance| (0.0..=3.5).contains(distance)));
    assert!(notes(&made).contains("2 groups of 20, 20 bursts"), "{}", notes(&made));
    let one = GroupsSettings {
        groups: Some(Count::<_, u8, _>::bounded(1)),
        ..by_length_and_decay()
    };
    let one = numbers(&groups(&two_kinds(), one).expect("a group"), 0, 0);
    assert!(one.iter().all(|group| *group == 1.0), "{one:?}");
}

#[test]
fn one_burst_is_in_no_group() {
    let made = groups(&[("Length", "s", vec![0.01])], GroupsSettings::default()).expect("no group");
    assert!(numbers(&made, 0, 0)[0].is_nan());
    assert!(notes(&made).contains("No group: a single burst has none"), "{}", notes(&made));
    assert!(notes(&made).contains("no column of that name: Peak, Energy"), "{}", notes(&made));
}

#[test]
fn a_burst_without_a_decay_is_in_no_group_and_is_counted() {
    let mut columns = two_kinds();
    columns[1].2[3] = f64::NAN;
    let made = groups(&columns, by_length_and_decay()).expect("groups");
    assert!(numbers(&made, 0, 0)[3].is_nan());
    assert!(notes(&made).contains("1 burst without a value"), "{}", notes(&made));
}

#[test]
fn groups_by_nothing_are_refused() {
    let none = GroupsSettings {
        length: false,
        peak: false,
        energy: false,
        ..GroupsSettings::default()
    };
    assert_eq!(refused_field(groups(&two_kinds(), none)).0, "by");
    let far = GroupsSettings { reach: 0.0, ..GroupsSettings::default() };
    assert_eq!(refused_field(groups(&two_kinds(), far)).0, "reach");
    let shape = GroupsSettings { by: GroupsBy::Shape, ..GroupsSettings::default() };
    assert!(unfit_reason(groups(&two_kinds(), shape)).contains("Shape 1"));
}
