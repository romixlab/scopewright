//! Tables made from recorded tracks: the bins of a histogram, the names of columns and what a run keeps.

use eventfull_core::{RunId, TrackId};
use eventfull_dataset::NAME_BYTES_MAX;
use sw_data::derive::{Spread, column_names, item_of, of_item};
use sw_items::derived_table::{DerivedShown, DerivedTableOwned, DerivedWhatOwned};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// The counts of `bins` bins over `values`, with the edges below them.
fn counted(values: &[f64], bins: u32) -> (Vec<f64>, Vec<u64>) {
    let mut spread = Spread::default();
    for value in values {
        spread.add(*value);
    }
    let mut bins = spread.bins(Count::new(bins), 1).expect("a number");
    for value in values {
        bins.count(0, *value);
    }
    let (low, _, mut counts) = bins.rows();
    (low, counts.remove(0))
}

#[test]
fn a_number_on_an_edge_falls_in_the_bin_above_and_the_most_in_the_last() {
    let (low, counts) = counted(&[0.0, 1.0, 1.5, 2.0, 4.0], 4);
    assert_eq!(low, [0.0, 1.0, 2.0, 3.0]);
    assert_eq!(counts, [1, 2, 1, 1]);
}

#[test]
fn numbers_that_are_all_the_same_make_one_bin() {
    assert_eq!(counted(&[2.5; 3], 10), (vec![2.5], vec![3]));
}

#[test]
fn numbers_as_far_apart_as_can_be_are_all_counted() {
    let (low, counts) = counted(&[f64::MIN, 0.0, f64::MAX], 3);
    assert!(low.iter().all(|edge| edge.is_finite()), "{low:?}");
    assert_eq!(counts, [1, 1, 1]);
}

#[test]
fn a_number_without_an_end_lies_in_no_bin() {
    let mut spread = Spread::default();
    assert!(!spread.add(f64::INFINITY));
    assert!(!spread.add(f64::NAN));
    assert!(spread.bins(Count::new(4), 1).is_none(), "nothing was taken in");
    assert!(spread.add(1.0));
}

#[test]
fn names_of_columns_are_unlike_each_other_and_not_too_long() {
    let long = "x".repeat(NAME_BYTES_MAX + 10);
    let names = column_names(["a", "a", long.as_str(), long.as_str()]);
    assert_eq!(names[0], "a");
    let unlike: std::collections::HashSet<&String> = names.iter().collect();
    assert_eq!(unlike.len(), names.len(), "{names:?}");
    assert!(names.iter().all(|name| !name.is_empty() && name.len() <= NAME_BYTES_MAX), "{names:?}");
}

#[test]
fn what_a_run_keeps_reads_back_as_it_was() {
    let run = RunId { record: [3; 16], nonce: 1 };
    let made = DerivedTableOwned {
        run,
        track: TrackId(4),
        start: Nanos::new(-5),
        end: Nanos::new(10),
        is_whole: false,
        shift: Nanos::new(7),
        what: DerivedWhatOwned::Histogram { field: None, bins: Count::new(12) },
        shown: MaxLen::new(vec![DerivedShown { run, first: Nanos::new(1), last: Nanos::new(2) }]).expect("one"),
        shown_left_out: Count::new(0),
    };
    let item = item_of(&made).expect("written");
    assert_eq!(of_item(&item), Some(made));
}
