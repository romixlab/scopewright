//! Calls that are not whole, and what is said of them.

use crate::made::{BASE, Bus, HALF, SCL, SDA, decode, lines, run, to};
use sw_decode_i2c_lines::I2cParams;
use sw_lines::{Levels, LineStep, encode};

fn level(at: i64, levels: Levels) -> LineStep<'static> {
    LineStep::Level { at, value: levels.value(), other: levels.unknown() }
}

#[test]
fn a_call_open_at_the_end_says_so() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50), 0x11]);
    bus.bits(4, 0xF0);
    assert_eq!(lines(&bus.changes), ["0x50 W 11: failed: the recording ends before its stop"]);
    let mut bus = Bus::new();
    bus.start();
    bus.bits(4, 0xA0);
    assert_eq!(lines(&bus.changes), ["0x00: failed: the recording ends before its stop; the address is not known"]);
}

#[test]
fn a_gap_cuts_a_call_and_the_rest_waits_for_a_start() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50), 0x11]);
    let head = (BASE, 0b11, None);
    let mut items = vec![
        encode(head, &[], Some(level(0, bus.changes[0].1))),
        encode(head, &bus.changes[1..], None),
    ];
    let from = bus.now + 10;
    bus.now += 50_000;
    items.push(encode(head, &[], Some(LineStep::Gap { from, to: bus.now })));
    items.push(encode(head, &[], Some(level(bus.now, bus.levels))));
    bus.changes = vec![(bus.now, bus.levels)];
    bus.now += HALF;
    bus.bytes(&[0x33]);
    bus.stop();
    bus.start();
    bus.bytes(&[to(0x51), 0x44]);
    bus.stop();
    items.push(encode(head, &bus.changes[1..], None));
    let told = run(I2cParams::default(), &items);
    assert_eq!(told.lines(), ["0x50 W 11: failed: samples are missing before its stop", "0x51 W 44"]);
    assert_eq!(told.calls[0].end.get(), from);
}

#[test]
fn lines_that_begin_inside_a_call_are_read_from_the_next_start() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50), 0x11, 0x22]);
    bus.start();
    bus.bytes(&[to(0x50), 0x33]);
    bus.stop();
    // the first level is one inside the byte 22
    assert_eq!(lines(&bus.changes[40..]), ["0x50 W 33"]);
}

#[test]
fn an_unknown_bit_ends_the_call_and_is_named() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50), 0x11]);
    bus.bits(2, 0xFF);
    bus.bit(None);
    bus.bits(5, 0xFF);
    bus.bit(Some(false));
    bus.stop();
    bus.start();
    bus.bytes(&[to(0x50)]);
    bus.bits(8, 0x22);
    bus.bit(None);
    bus.stop();
    bus.start();
    bus.bits(7, to(0x50));
    bus.bit(None);
    bus.bit(Some(false));
    bus.stop();
    let expected = [
        "0x50 W 11: failed: SDA is not known at bit 5 of byte 2 of part 1",
        "0x50 W : failed: SDA is not known at the acknowledge of byte 1 of part 1",
        "0x00: failed: SDA is not known at bit 0 of the address of part 1; the address is not known",
    ];
    assert_eq!(lines(&bus.changes), expected);
}

#[test]
fn a_level_unknown_for_a_part_of_the_high_clock_is_not_guessed() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50)]);
    bus.bit(Some(true));
    bus.now -= HALF / 2;
    bus.set(SDA, None);
    bus.now += HALF / 4;
    bus.set(SDA, Some(true));
    bus.now += HALF / 4;
    bus.bits(7, 0xFF);
    bus.bit(Some(false));
    bus.stop();
    assert_eq!(lines(&bus.changes), ["0x50 W : failed: SDA is not known at bit 7 of byte 1 of part 1"]);
}

#[test]
fn an_unknown_clock_ends_the_call() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50), 0x11]);
    bus.set(SCL, None);
    bus.now += HALF;
    bus.bytes(&[0x22]);
    bus.stop();
    bus.start();
    bus.bytes(&[to(0x50), 0x33]);
    bus.stop();
    let lost = "0x50 W 11: failed: SCL is not known in byte 2 of part 1";
    assert_eq!(lines(&bus.changes), [lost, "0x50 W 33"]);
}

#[test]
fn a_stop_or_start_inside_a_byte_is_told() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50)]);
    bus.bits(3, 0xFF);
    bus.stop();
    bus.start();
    bus.bytes(&[to(0x50)]);
    bus.bits(8, 0x12);
    bus.start();
    bus.bytes(&[to(0x50), 0x34]);
    bus.stop();
    bus.start();
    bus.stop();
    let expected = [
        "0x50 W : failed: a stop came after 3 of the 9 bits of byte 1 of part 1",
        "0x50 W : failed: a repeated start came after 8 of the 9 bits of byte 1 of part 1",
        "0x50 W 34",
        "0x00: failed: a stop came right after the start; the address is not known",
    ];
    assert_eq!(lines(&bus.changes), expected);
}

#[test]
fn half_a_ten_bit_address_is_no_address() {
    let mut bus = Bus::new();
    bus.start();
    bus.byte(0b1111_0010, false);
    bus.stop();
    bus.start();
    bus.byte(0b1111_0010, true);
    bus.stop();
    bus.start();
    bus.bytes(&[0b1111_0011]);
    bus.read(&[0x22]);
    bus.stop();
    let expected = [
        "0x00: failed: the upper half of a 10-bit address was not acknowledged; the address is not known",
        "0x00: failed: only the upper half of a 10-bit address was sent; the address is not known",
        "0x00 R 22: failed: a 10-bit read without its whole address before it; the address is not known",
    ];
    assert_eq!(lines(&bus.changes), expected);
}

#[test]
fn more_than_an_item_holds_is_told() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50)]);
    bus.bytes(&[0xA5; 513]);
    bus.stop();
    for _ in 0..17 {
        bus.start();
        bus.bytes(&[to(0x51), 0x01]);
    }
    bus.stop();
    let told = decode(I2cParams::default(), None, &bus.changes);
    let ends: Vec<String> = told.lines().iter().filter_map(|line| Some(line.split_once("failed: ")?.1.to_owned())).collect();
    let long = "part 1 has more than 512 bytes: the rest is left out";
    assert_eq!(ends, [long, "it has more than 16 parts: the rest is left out"]);
    assert_eq!((told.calls.len(), told.calls[1].parts.len()), (2, 16));
    assert!(told.lines()[0].starts_with("0x50 W A5 A5"));
}
