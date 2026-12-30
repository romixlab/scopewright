//! Where bits lie: both byte orders, signs, multiplexing.

use sw_dbc::{Database, parse};
use sw_items::can::RawNumber;

/// A file of one message of 8 bytes with `signals`.
fn file(signals: &str) -> Database {
    let database = parse(format!("BO_ 1 M: 8 X\n{signals}\n").as_bytes());
    assert_eq!(database.problems, []);
    database
}

/// The raw number of a signal `layout` in `data`.
fn raw(layout: &str, data: [u8; 8]) -> RawNumber {
    let database = file(&format!(" SG_ S : {layout} (1,0) [0|0] \"\" X"));
    let (_, _, signal) = database.find("M.S").expect("the signal");
    signal.raw(&data).expect("in the frame")
}

#[test]
fn intel_signals_start_at_their_lowest_bit() {
    let data = [0x34, 0x12, 0, 0, 0, 0, 0, 0x80];
    assert_eq!(raw("0|16@1+", data), RawNumber::Unsigned(0x1234));
    assert_eq!(raw("4|8@1+", data), RawNumber::Unsigned(0x23));
    assert_eq!(raw("63|1@1+", data), RawNumber::Unsigned(1));
    assert_eq!(raw("0|64@1+", data), RawNumber::Unsigned(0x8000_0000_0000_1234));
}

#[test]
fn motorola_signals_start_at_their_highest_bit() {
    let data = [0x12, 0x34, 0x56, 0, 0, 0, 0, 0];
    assert_eq!(raw("7|16@0+", data), RawNumber::Unsigned(0x1234));
    assert_eq!(raw("3|12@0+", data), RawNumber::Unsigned(0x234));
    assert_eq!(raw("3|8@0+", data), RawNumber::Unsigned(0x23));
    assert_eq!(raw("7|64@0+", data), RawNumber::Unsigned(0x1234_5600_0000_0000));
}

#[test]
fn signed_signals_keep_their_sign() {
    let data = [0xFE, 0x0F, 0, 0, 0, 0, 0, 0];
    assert_eq!(raw("0|8@1-", data), RawNumber::Signed(-2));
    assert_eq!(raw("0|12@1-", data), RawNumber::Signed(-2));
    assert_eq!(raw("0|16@1-", data), RawNumber::Signed(0x0FFE));
    assert_eq!(raw("0|64@1-", [0xFF; 8]), RawNumber::Signed(-1));
}

#[test]
fn a_value_is_scaled_and_held_to_its_limits() {
    let database = file(" SG_ T : 0|8@1+ (0.5,-40) [-40|80] \"degC\" X");
    let (_, _, signal) = database.find("M.T").expect("the signal");
    let raw = signal.raw(&[200, 0]).expect("in the frame");
    assert_eq!(signal.value(raw), 60.0);
    assert!(!signal.is_outside(80.0));
    assert!(signal.is_outside(80.5));
    assert_eq!(signal.raw(&[]), None, "a frame without its byte");
}

#[test]
fn a_selector_picks_the_signals_of_its_value() {
    let database =
        file(" SG_ P M : 0|8@1+ (1,0) [0|0] \"\" X\n SG_ A m0 : 8|8@1+ (1,0) [0|0] \"\" X\n SG_ B m1 : 8|8@1+ (1,0) [0|0] \"\" X");
    let message = database.messages.values().next().expect("the message");
    let picked = |page: u8| {
        let data = [page, 0, 0, 0, 0, 0, 0, 0];
        message.picked(&data).map(|signal| signal.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(picked(0), ["P", "A"]);
    assert_eq!(picked(1), ["P", "B"]);
    assert_eq!(picked(9), ["P"]);
}
