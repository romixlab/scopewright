//! One region of a curve.

use crate::made::{even, notes, numbers, over, refused_field, region, run_with, same_bits, turned};
use eventfull_curve::{Curve, Region, cut};
use eventfull_step_module::api::{Relation, Rows};
use eventfull_step_module::tables::{ColumnAt, DrawnRegionsOwned};
use sw_steps::CutSettingsOwned;

fn curve() -> (Vec<f64>, Vec<f64>) {
    let x = even(0.0, 1.0, 100);
    let mut y = over(&x, 1.0, |x| x);
    y[25] = f64::NAN;
    (x, y)
}

#[test]
fn the_rows_of_the_region_stay_in_their_order() {
    let (x, y) = curve();
    let own = CutSettingsOwned { kept: region(20.0, 40.0) };
    let direct = cut(&Curve::new(&x, &y).expect("rising"), Region::new(20.0, 40.0).expect("a region")).expect("rows");
    let made = run_with("cut", &x, &y, &own).expect("it runs");
    same_bits(&numbers(&made, 0, 0), &direct.x);
    same_bits(&numbers(&made, 0, 1), &direct.y);
    assert_eq!(made.tables[0].rows, Rows::Own { rows: None });
    let at = |column| Relation::Replaces(ColumnAt { table: 0, column });
    assert_eq!(made.tables[0].relations, [at(0), at(1)]);
    assert_eq!(notes(&made), "told: 21 of 100 rows kept, from 20 to 40 1/cm.\n");

    let falling = run_with("cut", &turned(&x), &turned(&y), &own).expect("it runs");
    same_bits(&numbers(&falling, 0, 0), &turned(&direct.x));
    same_bits(&numbers(&falling, 0, 1), &turned(&direct.y));
}

#[test]
fn a_region_that_keeps_nothing_is_named() {
    let (x, y) = curve();
    for kept in [
        DrawnRegionsOwned::default(),
        region(200.0, 300.0),
        DrawnRegionsOwned { unit: "nm".into(), ..region(20.0, 40.0) },
    ] {
        assert_eq!(refused_field(run_with("cut", &x, &y, &CutSettingsOwned { kept })).0, "kept");
    }
}
