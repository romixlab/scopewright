//! The tracks and what waits of them, without an app.

use super::{LINES, New, Piece, Told, Waiting};
use crate::{LogError, Samples, Unit, Value};
use core::num::NonZeroU16;
use sw_capture_api::TrackKind;
use ww_quantity::parse_quantity;
use ww_si::Nanos;
use ww_si::units::Hertz;

fn quantity(text: &str) -> New {
    New::Value(TrackKind::State, Value::Quantity(Box::new(parse_quantity(text, None).expect("a quantity"))))
}

fn number(number: f64) -> New {
    New::Value(TrackKind::State, Value::Number(number))
}

/// `count` samples of 1 kHz.
fn wave(count: usize) -> New {
    New::Samples(Samples {
        values: vec![1.0; count],
        unit: Unit::plain(),
        rate: Hertz::base(1_000.0),
        channels: NonZeroU16::MIN,
    })
}

/// Puts `new` on `name` at `at`.
fn put(waiting: &mut Waiting, name: &str, new: New, at: i64, kept: bool) -> Result<(), LogError> {
    let nth = waiting.track(name, &new)?;
    waiting.put(nth, new, (Some(Nanos::new(at)), Nanos::new(at)), kept)
}

/// The values of the first load of the track `name`.
fn taken(waiting: &mut Waiting, name: &str) -> Vec<(i64, Told)> {
    let loads = waiting.take();
    let load = loads.into_iter().find(|load| load.head.name == name).expect("something waits");
    let value = |piece: Piece| match piece {
        Piece::Value(at, told) => (at.get(), told),
        Piece::Note(at, text, _) => (at.get(), Told::Text(text)),
        Piece::Block(block) => panic!("a block at {:?}", block.at),
    };
    load.pieces.into_iter().map(value).collect()
}

#[test]
fn the_first_value_fixes_the_unit() {
    let mut waiting = Waiting::default();
    put(&mut waiting, "rail", quantity("3300 mV"), 1, true).expect("taken");
    put(&mut waiting, "rail", quantity("5 V"), 2, true).expect("taken");
    let refused = put(&mut waiting, "rail", quantity("1 A"), 3, true).expect_err("another unit");
    assert_eq!(
        refused,
        LogError::Unit {
            name: "rail".to_owned(),
            given: "A".to_owned(),
            track: "V".to_owned()
        }
    );
    assert!(put(&mut waiting, "rail", number(5.0), 3, true).is_err(), "a plain number is no voltage");
    assert_eq!(taken(&mut waiting, "rail"), [(1, Told::Number(3.3)), (2, Told::Number(5.0))]);
}

#[test]
fn what_was_dropped_is_told_where_it_is_missing() {
    let mut waiting = Waiting::default();
    put(&mut waiting, "x", number(1.0), 1, true).expect("taken");
    put(&mut waiting, "x", number(2.0), 2, false).expect("dropped");
    put(&mut waiting, "x", number(3.0), 3, false).expect("dropped");
    put(&mut waiting, "x", number(4.0), 4, true).expect("taken");
    assert_eq!(waiting.dropped.get(), 2);
    let text = Told::Text("2 values dropped: Scopewright was away or slow".to_owned());
    assert_eq!(taken(&mut waiting, "x"), [(1, Told::Number(1.0)), (2, text), (4, Told::Number(4.0))]);
    assert_eq!(waiting.held.get(), 0);
}

#[test]
fn a_series_that_misses_samples_leaves_a_gap_and_a_line() {
    let mut waiting = Waiting::default();
    put(&mut waiting, "wave", wave(10), 0, true).expect("taken");
    put(&mut waiting, "wave", wave(10), 10_000_000, false).expect("dropped");
    put(&mut waiting, "wave", wave(10), 20_000_000, true).expect("taken");
    waiting.take();
    let loads = waiting.take();
    let Some(Piece::Block(block)) = loads.first().and_then(|load| load.pieces.first()) else {
        panic!("samples wait")
    };
    assert_eq!((block.at.get(), block.follows), (20_000_000, false));
    assert_eq!(waiting.dropped.get(), 10);
}

#[test]
fn a_line_tells_of_a_series() {
    let mut waiting = Waiting::default();
    put(&mut waiting, "wave", wave(10), 0, false).expect("dropped");
    waiting.tell_all(Nanos::new(5));
    let text = Told::Text("wave: 10 values dropped: Scopewright was away or slow".to_owned());
    assert_eq!(taken(&mut waiting, LINES), [(5, text)]);
}

#[test]
fn a_time_before_the_last_value_is_refused_and_one_not_given_never_is() {
    let mut waiting = Waiting::default();
    put(&mut waiting, "x", number(1.0), 10, true).expect("taken");
    assert_eq!(put(&mut waiting, "x", number(2.0), 9, true), Err(LogError::Order("x".to_owned())));
    let nth = waiting.track("x", &number(3.0)).expect("it fits");
    waiting.put(nth, number(3.0), (None, Nanos::new(9)), true).expect("another thread was first");
    assert_eq!(taken(&mut waiting, "x"), [(10, Told::Number(1.0)), (10, Told::Number(3.0))]);
}

#[test]
fn a_load_put_back_goes_first_again() {
    let mut waiting = Waiting::default();
    put(&mut waiting, "x", number(1.0), 1, true).expect("taken");
    let load = waiting.take().remove(0);
    put(&mut waiting, "x", number(2.0), 2, true).expect("taken");
    waiting.put_back(load);
    assert_eq!(waiting.held.get(), 2);
    assert_eq!(taken(&mut waiting, "x"), [(1, Told::Number(1.0)), (2, Told::Number(2.0))]);
}

#[test]
fn a_number_that_is_not_finite_goes_as_its_text() {
    let mut waiting = Waiting::default();
    put(&mut waiting, "x", number(f64::NAN), 1, true).expect("taken");
    assert_eq!(taken(&mut waiting, "x"), [(1, Told::Text("NaN".to_owned()))]);
}

#[test]
fn a_name_holds_samples_or_values() {
    let mut waiting = Waiting::default();
    put(&mut waiting, "x", number(1.0), 1, true).expect("taken");
    assert_eq!(put(&mut waiting, "x", wave(2), 2, true), Err(LogError::Kind("x".to_owned())));
    assert_eq!(put(&mut waiting, "  ", number(1.0), 1, true), Err(LogError::Name(String::new())));
}
