//! Spikes found and replaced.

use crate::made::{ACROSS, VALUES, described, even, figure, goes_in, notes, numbers, over, refused_field, run_on, run_with, same_bits};
use eventfull_curve::{Curve, SpikeSettings, remove_spikes};
use eventfull_dataset::{Column, Columns, Conditions, HeldTable, Role, Values};
use eventfull_step_module::api::Relation;
use eventfull_step_module::tables::{ColumnAt, MarkAt};
use exact_units::Count;
use sw_steps::{SpikeDirection, SpikesSettings};

const SIGNAL: ColumnAt = ColumnAt { table: 0, column: 1 };

/// A slope with a little noise, 50 more in row 40 and 30 more in row 60.
fn spiky() -> (Vec<f64>, Vec<f64>) {
    let x = even(0.0, 1.0, 120);
    let mut y = over(&x, 0.2, |x| 0.1 * x);
    y[40] += 50.0;
    y[60] += 30.0;
    (x, y)
}

#[test]
fn both_spikes_are_those_of_the_curve_crate_with_place_and_height() {
    let (x, y) = spiky();
    let made = run_with("spikes", &x, &y, &SpikesSettings::default()).expect("it runs");
    let direct = remove_spikes(&Curve::new(&x, &y).expect("rising"), &SpikeSettings::default()).expect("clean");
    same_bits(&numbers(&made, 0, 0), &direct.y);
    same_bits(&numbers(&made, 0, 1), &direct.removed);
    assert_eq!(made.tables[0].relations, [Relation::Replaces(SIGNAL), Relation::TakenFrom(SIGNAL)]);
    let volts = |name: &str| (name.to_owned(), VALUES.to_owned());
    assert_eq!(described(&made, 0), [volts("Signal"), volts("Signal spikes")]);

    let marks: Vec<MarkAt> = made.findings.marks.iter().map(|mark| mark.at).collect();
    assert_eq!(marks, [MarkAt::Point(40.0), MarkAt::Point(60.0)]);
    assert!(made.findings.marks[0].name.starts_with("Spike, height "), "{:?}", made.findings.marks);
    let (height, error, unit) = figure(&made, &format!("Height of the spike at 40 {ACROSS}"));
    assert_eq!((height, error, unit.as_str()), (direct.spikes[0].height, None, VALUES));
    let notes = notes(&made);
    assert!(notes.contains("told: 2 spikes were replaced"), "{notes}");
    assert!(notes.contains("less than 3 rows wide"), "{notes}");
}

#[test]
fn a_band_of_three_rows_survives_the_default_width() {
    let x = even(0.0, 1.0, 120);
    // a Gauss band of 3 rows at half its height
    let y = over(&x, 0.2, |x| 100.0 * (-4.0 * core::f64::consts::LN_2 * ((x - 50.0) / 3.0).powi(2)).exp());
    let made = run_with("spikes", &x, &y, &SpikesSettings::default()).expect("it runs");
    same_bits(&numbers(&made, 0, 0), &y);
    let notes = notes(&made);
    assert!(notes.contains("No spike was found") && notes.contains("noise of the whole curve is"), "{notes}");
    assert!(made.findings.marks.is_empty());
}

#[test]
fn a_spike_that_points_down_is_found_where_asked_for() {
    let (x, y) = spiky();
    let y: Vec<f64> = y.iter().map(|y| -y).collect();
    let down = SpikesSettings { direction: SpikeDirection::Down, ..SpikesSettings::default() };
    let marks = |settings: &SpikesSettings| run_with("spikes", &x, &y, settings).expect("it runs").findings.marks.len();
    assert_eq!((marks(&down), marks(&SpikesSettings::default())), (2, 0));
}

#[test]
fn a_setting_out_of_range_is_named() {
    let (x, y) = spiky();
    let usual = SpikesSettings {
        width: Count::<_, u16, _>::bounded(1),
        ..SpikesSettings::default()
    };
    for (field, settings) in [
        ("threshold", SpikesSettings { threshold: 0.0, ..usual }),
        ("share", SpikesSettings { share: 0.5, ..usual }),
        ("share", SpikesSettings { share: f64::NAN, ..usual }),
        ("direction", SpikesSettings { direction: SpikeDirection::Unknown(9), ..usual }),
    ] {
        assert_eq!(refused_field(run_with("spikes", &x, &y, &settings)).0, field);
    }
}

#[test]
fn a_long_unit_does_not_break_the_names() {
    let (x, y) = spiky();
    let unit = "m".repeat(255);
    let shift = Column::number("Shift", unit.as_str()).role(Role::Independent);
    let columns = Columns::new(vec![shift, Column::number("Signal", unit.as_str())]).expect("two columns");
    let table = HeldTable::new(columns, Conditions::default(), vec![Values::Numbers(x), Values::Numbers(y)]).expect("a table");
    let made = run_on("spikes", &[goes_in(&table)], &[]).expect("it runs");
    assert_eq!((made.findings.marks.len(), made.findings.figures.len()), (2, 2));
    assert!(made.findings.figures[0].name.starts_with("Height of the spike at 40 m"));
}
