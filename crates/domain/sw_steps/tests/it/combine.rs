//! Repeated scans made into one curve.

use crate::made::{ACROSS, VALUES, described, even, figure, lorentz, near, notes, numbers, refused_field, run_on, turned, unfit_reason};
use eventfull_curve::{CombineSettings as Direct, Curve, combine_scans};
use eventfull_dataset::{Column, ColumnIndex, Columns, Conditions, HeldTable, Role, TableSource as _, Values};
use eventfull_step_module::tables::MarkAt;
use eventfull_step_module::value;
use exact_units::{Count, Fixed};
use sw_step_run::{GoesIn, Made, StepError};
use sw_steps::CombineSettings;

/// Nearly normal noise of the deviation 3, another for each scan.
fn rough(scan: u64, rows: usize) -> Vec<f64> {
    let mut state = 77 + 1000 * scan;
    let mut next = || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 40) as f64 / f64::from(1 << 24) - 0.5
    };
    (0..rows).map(|_| 3.0 * (0..12).map(|_| next()).sum::<f64>()).collect()
}

/// So many scans of one band, each on its own level, and a cosmic ray in the second.
fn scans(count: u64) -> (Vec<f64>, Vec<Vec<f64>>) {
    let x = even(1400.0, 1.0, 400);
    let scan = |scan: u64| {
        let level = 200.0 + 30.0 * scan as f64;
        x.iter()
            .zip(rough(scan, 400))
            .map(|(x, rough)| level + lorentz(*x, 50.0, 1590.0, 20.0) + rough)
            .collect()
    };
    let mut scans: Vec<Vec<f64>> = (0..count).map(scan).collect();
    scans[1][100] += 700.0;
    (x, scans)
}

/// A table of these columns of values.
fn table(x: &[f64], scans: &[&[f64]], unit: &str) -> HeldTable {
    let mut columns = vec![Column::number("Shift", ACROSS).role(Role::Independent)];
    columns.extend((1..=scans.len()).map(|scan| Column::number(&format!("Counts {scan}"), unit)));
    let cells = core::iter::once(x)
        .chain(scans.iter().copied())
        .map(|cells| Values::Numbers(cells.to_vec()))
        .collect();
    HeldTable::new(Columns::new(columns).expect("columns"), Conditions::default(), cells).expect("a table")
}

/// Runs the step on each table as a file, all its columns of values as scans.
fn run(tables: &[HeldTable], own: &CombineSettings) -> Result<Made, StepError> {
    fn goes_in((table, at): (&HeldTable, usize)) -> GoesIn<'_> {
        let count = table.columns().len() as u32;
        let values = (1..count).map(|column| (ColumnIndex::new(column), 1));
        let columns = core::iter::once((ColumnIndex::new(0), 0)).chain(values).collect();
        GoesIn { input: 0, name: format!("file {at}"), table, columns }
    }
    let goes: Vec<GoesIn<'_>> = tables.iter().zip(1..).map(goes_in).collect();
    run_on("combine", &goes, &[value(own).expect("it has bytes")])
}

fn files(x: &[f64], scans: &[Vec<f64>]) -> Vec<HeldTable> {
    scans.iter().map(|scan| table(x, &[scan], VALUES)).collect()
}

#[test]
fn files_and_columns_give_the_curve_of_the_curve_crate() {
    let (x, scans) = scans(5);
    let curves: Vec<Curve<'_>> = scans.iter().map(|y| Curve::new(&x, y).expect("rising")).collect();
    let direct = combine_scans(&curves, &Direct::default()).expect("one curve");
    let columns: Vec<&[f64]> = scans.iter().map(Vec::as_slice).collect();
    let own = CombineSettings::default();
    for (tables, name) in [(files(&x, &scans), "file 2"), (vec![table(&x, &columns, VALUES)], "Counts 2")] {
        let made = run(&tables, &own).expect("it runs");
        assert_eq!(numbers(&made, 0, 0), x);
        assert_eq!(numbers(&made, 0, 1), direct.y);
        assert_eq!(numbers(&made, 0, 2), direct.error);
        let [mark] = &made.findings.marks[..] else {
            panic!("{:?}", made.findings.marks)
        };
        assert_eq!((mark.name.clone(), mark.at), (format!("Left out of scan 2 ({name})"), MarkAt::Point(1500.0)));
        near(figure(&made, &format!("Level of scan 2 ({name})")).0, -30.0, 1.0);
        near(figure(&made, &format!("Noise of scan 2 ({name})")).0, 3.0, 0.6);
        let said = notes(&made);
        assert!(said.starts_with("told: 5 scans make one curve. Half of its points have an error of 1."), "{said}");
        assert!(said.contains("told: 1 value was left out"), "{said}");
        assert!(!said.contains("doubtful"), "{said}");
    }
}

#[test]
fn the_error_belongs_to_the_values() {
    let (x, scans) = scans(3);
    let made = run(&files(&x, &scans), &CombineSettings::default()).expect("it runs");
    let columns = made.tables[0].table.columns();
    let roles: Vec<Role> = columns.iter().map(|column| column.role.clone()).collect();
    assert_eq!(roles, [Role::Independent, Role::Measured, Role::ErrorOf("Counts 1".into())]);
    assert_eq!(described(&made, 0)[2], ("Counts 1 error".to_owned(), VALUES.to_owned()));
}

#[test]
fn a_file_that_falls_is_one_of_the_others() {
    let (x, scans) = scans(4);
    let mut tables = files(&x, &scans);
    let straight = run(&tables, &CombineSettings::default()).expect("it runs");
    tables[2] = table(&turned(&x), &[&turned(&scans[2])], VALUES);
    let made = run(&tables, &CombineSettings::default()).expect("it runs");
    assert_eq!(numbers(&made, 0, 1), numbers(&straight, 0, 1));
}

#[test]
fn scans_that_change_are_told() {
    let (x, mut scans) = scans(4);
    for (scan, y) in scans.iter_mut().enumerate() {
        let bend = 40.0 * scan as f64;
        y.iter_mut().zip(&x).for_each(|(y, x)| *y += bend * ((x - 1600.0) / 200.0).powi(2));
    }
    let said = notes(&run(&files(&x, &scans), &CombineSettings::default()).expect("it runs"));
    assert!(said.contains("doubtful: The scans lie "), "{said}");
    let bent = CombineSettings {
        level: Some(Fixed::<_, _, u8, _>::bounded(2)),
        ..CombineSettings::default()
    };
    let said = notes(&run(&files(&x, &scans), &bent).expect("it runs"));
    assert!(!said.contains("The scans lie "), "{said}");
}

#[test]
fn scans_that_do_not_fit_are_refused() {
    let (x, scans) = scans(3);
    let own = CombineSettings::default();
    let two = unfit_reason(run(&files(&x, &scans[..2]), &own));
    assert_eq!(two, "2 scans, at least 3 are needed.");
    let mut moved = files(&x, &scans);
    let shifted: Vec<f64> = x.iter().map(|x| x + 0.5).collect();
    moved[2] = table(&shifted, &[&scans[2]], VALUES);
    let why = unfit_reason(run(&moved, &own));
    assert!(why.starts_with("At 1400 1/cm the rows are at other places than in the first scan."), "{why}");
    moved[2] = table(&x, &[&scans[2]], "A");
    assert_eq!(unfit_reason(run(&moved, &own)), "This column is in \"A\", and that of the first scan in \"V\".");
    for (field, own) in [
        ("threshold", CombineSettings { threshold: 1.0, ..own }),
        ("window", CombineSettings { window: Count::<_, u16, _>::bounded(30), ..own }),
    ] {
        assert_eq!(refused_field(run(&files(&x, &scans), &own)).0, field);
    }
}
