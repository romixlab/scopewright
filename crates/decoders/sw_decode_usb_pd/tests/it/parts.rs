//! Extended messages in parts.

use crate::wire::{Wire, bytes, only};
use sw_items::pd::{PdBodyOwned, PdKind, PdMessageOwned, PdSupply, PdTrouble};
use ww_si::Bytes;

const FIRST: &str = "a9f1 1e80 000102030405060708090a0b0c0d0e0f10111213141516171819";
const LAST: &str = "a9a1 1e88 1a1b1c1d 0000";

fn data(message: &PdMessageOwned) -> &[u8] {
    match &message.body {
        PdBodyOwned::Data { data } => data,
        other => panic!("no data: {other:?}"),
    }
}

#[test]
fn the_last_part_holds_the_whole_message() {
    let mut wire = Wire::new();
    wire.received(FIRST);
    wire.received(LAST);
    let messages = wire.finish();
    assert_eq!(messages[0].kind, PdKind::SecurityResponse);
    assert_eq!(messages[0].body, PdBodyOwned::Part { part: 0, size: Bytes::new(30) });
    let whole: Vec<u8> = (0..30).collect();
    assert_eq!(data(&messages[1]), whole);
}

#[test]
fn a_repeated_part_counts_once() {
    let mut wire = Wire::new();
    for part in [FIRST, FIRST, LAST, LAST] {
        wire.received(part);
    }
    let messages = wire.finish();
    let whole: Vec<u8> = (0..30).collect();
    assert_eq!(data(&messages[2]), whole);
    assert_eq!(data(&messages[3]), whole);
}

#[test]
fn a_part_without_the_one_before_it_says_so() {
    let missing = PdBodyOwned::Unreadable { trouble: PdTrouble::PartMissing };
    assert_eq!(only(LAST).body, missing);
    // a soft reset starts the talk over
    let mut wire = Wire::new();
    for part in [FIRST, "ad01", LAST] {
        wire.received(part);
    }
    assert_eq!(wire.finish()[2].body, missing);
}

#[test]
fn a_short_message_leaves_out_the_filling() {
    let message = only("88b0 0780 01020304050607 000000");
    assert_eq!(message.kind, PdKind::SecurityRequest);
    assert_eq!(data(&message), bytes("01020304050607"));
}

#[test]
fn a_long_list_is_read_when_it_is_whole() {
    let mut wire = Wire::new();
    wire.received("b1f1 2480 2c9101082cd102002cb10400f441060000000000000000000000");
    wire.sent("9190 008c 0000");
    wire.received("b1b1 2488 0000f4c108008c9630d2");
    let messages = wire.finish();
    assert_eq!(messages[1].body, PdBodyOwned::PartAsked { part: 1 });
    let PdBodyOwned::Offer { supplies, .. } = &messages[2].body else {
        panic!("{messages:?}");
    };
    assert_eq!(supplies.len(), 9);
    assert_eq!(supplies[6], PdSupply::Empty);
    assert!(matches!(supplies[8], PdSupply::AdjustableEpr { .. }), "{supplies:?}");
}
