//! Clean signals of whole calls.

use crate::made::{BITS, Bus, HALF, SCL, decode, from, lines, to};
use sw_decode_i2c_lines::I2cParams;
use ww_si::Nanos;

#[test]
fn a_write_is_a_call_from_its_start_to_its_stop() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50), 0x10, 0xAB]);
    bus.stop();
    let told = decode(I2cParams::default(), None, &bus.changes);
    assert_eq!(told.lines(), ["0x50 W 10 AB"]);
    let end = 10_000 + HALF + 3 * BITS * 2 * HALF + 2 * HALF;
    assert_eq!((told.calls[0].start, told.calls[0].end), (Nanos::new(10_000), Nanos::new(end)));
    assert!(told.notes.is_empty(), "{:?}", told.notes);
}

#[test]
fn a_repeated_start_begins_a_part_and_the_last_byte_read_is_no_error() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x68), 0x75]);
    bus.start();
    bus.bytes(&[from(0x68)]);
    bus.read(&[0x71, 0x00, 0xFF]);
    bus.stop();
    assert_eq!(lines(&bus.changes), ["0x68 W 75 R 71 00 FF"]);
}

#[test]
fn a_ten_bit_address_is_read_from_both_its_bytes() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[0b1111_0100, 0x5A, 0x01]);
    bus.start();
    // the read repeats the upper half only
    bus.bytes(&[0b1111_0101]);
    bus.read(&[0x22]);
    bus.stop();
    bus.start();
    bus.bytes(&[0b1111_0000, 0x08, 0x02]);
    bus.stop();
    assert_eq!(lines(&bus.changes), ["0x25A W 01 R 22", "0x008 W 02"]);
}

#[test]
fn a_byte_that_nobody_acknowledged_is_named() {
    let mut bus = Bus::new();
    // no chip there
    bus.start();
    bus.byte(to(0x50), false);
    bus.stop();
    bus.start();
    bus.byte(from(0x51), false);
    bus.stop();
    // the second byte of data
    bus.start();
    bus.bytes(&[to(0x50), 0x01]);
    bus.byte(0x02, false);
    bus.stop();
    // the lower half of a 10-bit address
    bus.start();
    bus.bytes(&[0b1111_0110]);
    bus.byte(0x01, false);
    bus.stop();
    let expected = [
        "0x50 W : NACK on the address",
        "0x51 R ×0: NACK on the address",
        "0x50 W 01 02: NACK on byte 2 of part 1",
        "0x301 W : NACK on the address",
    ];
    assert_eq!(lines(&bus.changes), expected);
}

#[test]
fn a_part_after_a_repeated_start_may_be_refused() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50), 0x01]);
    bus.start();
    bus.bytes(&[to(0x50)]);
    bus.byte(0x02, false);
    bus.stop();
    assert_eq!(lines(&bus.changes), ["0x50 W 01 W 02: NACK on byte 1 of part 2"]);
}

#[test]
fn a_repeated_start_for_another_chip_or_after_a_refusal_begins_a_call() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50), 0x01]);
    bus.start();
    bus.bytes(&[to(0x51), 0x02]);
    bus.stop();
    // asked again until it answers
    bus.start();
    bus.byte(to(0x50), false);
    bus.start();
    bus.byte(to(0x50), true);
    bus.stop();
    let told = decode(I2cParams::default(), None, &bus.changes);
    assert_eq!(told.lines(), ["0x50 W 01", "0x51 W 02", "0x50 W : NACK on the address", "0x50 W "]);
    assert_eq!(told.calls[0].end, told.calls[1].start, "one goes on where the other ends");
}

#[test]
fn a_stretched_clock_is_no_error() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50), 0x10]);
    // the chip holds the clock low for 10 ms after it acknowledged, then inside a byte
    bus.set(SCL, Some(false));
    bus.now += 10_000_000;
    bus.bits(3, 0xAB);
    bus.set(SCL, Some(false));
    bus.now += 3_000_000;
    bus.bits(5, 0xAB << 3);
    bus.bit(Some(false));
    bus.stop();
    assert_eq!(lines(&bus.changes), ["0x50 W 10 AB"]);
}

#[test]
fn data_that_changes_with_the_falling_clock_is_no_start_or_stop() {
    // 45 ns before it is still less than SCL has to stay high after a start
    for follows in [-45, -1, 0, 1, 300] {
        let mut bus = Bus::following(follows);
        bus.start();
        bus.bytes(&[to(0x55), 0xAA, 0x55, 0x0F]);
        bus.start();
        bus.bytes(&[from(0x55)]);
        bus.read(&[0xA5]);
        bus.stop();
        assert_eq!(lines(&bus.changes), ["0x55 W AA 55 0F R A5"], "{follows} ns after the clock");
    }
}

#[test]
fn calls_that_follow_each_other_stay_apart() {
    let mut bus = Bus::new();
    for nth in 0..20 {
        bus.start();
        bus.bytes(&[to(0x20), nth]);
        bus.stop();
    }
    let expected: Vec<String> = (0..20).map(|nth| format!("0x20 W {nth:02X}")).collect();
    assert_eq!(lines(&bus.changes), expected);
}

#[test]
fn the_longest_call_is_whole() {
    let mut bus = Bus::new();
    let data: Vec<u8> = (0..=255).cycle().take(512).collect();
    for _ in 0..16 {
        bus.start();
        bus.bytes(&[to(0x50)]);
        bus.bytes(&data);
    }
    bus.stop();
    let told = decode(I2cParams::default(), None, &bus.changes);
    assert_eq!(told.calls.len(), 1);
    assert_eq!(told.calls[0].outcome, sw_items::i2c::I2cOutcomeOwned::Done);
    let write = sw_items::i2c::I2cPartOwned::Write { data: ww_api::prelude::MaxLen::new(data).expect("512 bytes") };
    assert!(told.calls[0].parts.iter().all(|part| *part == write));
    assert_eq!(told.calls[0].parts.len(), 16);
}
