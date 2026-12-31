//! Clean signals: what a transfer holds.

use crate::made::{ALL, BASE, Bus, CS, HALF, MISO, MOSI, SCK, decode, run};
use sw_decode_spi::{SpiMode, SpiParams};
use sw_items::spi::{SpiOutcomeOwned, SpiPart, SpiWordTime};
use sw_lines::{LineStep, encode};
use ww_si::{Count, Nanos};

const MODES: [SpiMode; 4] = [SpiMode::Mode0, SpiMode::Mode1, SpiMode::Mode2, SpiMode::Mode3];

/// A bus with one transfer of `9F 00` out and `FF EF` in.
fn one(mode: SpiMode) -> Bus {
    let mut bus = Bus::new(mode);
    bus.select(true);
    bus.bytes(&[0x9F, 0x00], &[0xFF, 0xEF]);
    bus.select(false);
    bus
}

#[test]
fn every_mode_reads_its_own_signal() {
    for mode in MODES {
        let told = decode(SpiParams { mode, ..SpiParams::default() }, (ALL, None), &one(mode).changes);
        assert_eq!(told.lines(), ["out 9F 00, in FF EF"], "{mode:?}");
        assert_eq!(told.transfers[0].part, SpiPart::Whole);
        assert!(told.notes.is_empty(), "{:?}", told.notes);
    }
}

#[test]
fn each_word_tells_its_time() {
    let told = decode(SpiParams::default(), (ALL, None), &one(SpiMode::Mode0).changes);
    let transfer = &told.transfers[0];
    assert_eq!((transfer.start, transfer.end), (Nanos::new(1_100), Nanos::new(1_200 + 32 * HALF + HALF)));
    let time = |after: i64| {
        Some(SpiWordTime {
            after: Nanos::new(after.unsigned_abs()),
            lasts: Nanos::new(14 * 100),
        })
    };
    let times: Vec<_> = transfer.words.iter().map(|word| word.time).collect();
    assert_eq!(times, [time(2 * HALF), time(18 * HALF)]);
}

#[test]
fn the_bit_order_and_the_word_size_are_the_buss() {
    let mut bus = Bus::new(SpiMode::Mode0);
    bus.select(true);
    bus.bytes(&[0b1000_0000, 0b0000_1111, 0b1111_0000], &[0; 3]);
    bus.select(false);
    let lsb = decode(SpiParams { lsb_first: true, ..SpiParams::default() }, (ALL, None), &bus.changes);
    assert_eq!(lsb.lines(), ["out 01 F0 0F, in 00 00 00"]);
    let long = decode(
        SpiParams { word: Count::<_, u8, _>::bounded(12), ..SpiParams::default() },
        (ALL, None),
        &bus.changes,
    );
    assert_eq!(long.lines(), ["out 800 FF0, in 000 000"]);
}

#[test]
fn a_word_that_is_not_finished_says_its_bits() {
    let mut bus = Bus::new(SpiMode::Mode0);
    bus.select(true);
    bus.bits(8, 0x9F, 0);
    bus.bits(3, 0b1010_0000, 0);
    bus.select(false);
    let told = decode(SpiParams::default(), (ALL, None), &bus.changes);
    assert_eq!(told.lines(), ["out 9F A0(3 bits), in 00 00(3 bits)"]);
}

#[test]
fn a_missing_data_line_is_no_line_of_zeros() {
    let bus = one(SpiMode::Mode0);
    let without = |line: u8| decode(SpiParams::default(), (ALL & !(1 << line), None), &bus.changes).lines();
    assert_eq!(without(MISO), ["out 9F 00"]);
    assert_eq!(without(MOSI), ["in FF EF"]);
}

#[test]
fn without_a_chip_select_a_pause_ends_a_transfer() {
    let mut bus = Bus::new(SpiMode::Mode0);
    bus.bytes(&[1, 2], &[0, 0]);
    bus.now += 3_000;
    bus.bytes(&[3], &[0]);
    let told = decode(SpiParams::default(), (ALL & !(1 << CS), None), &bus.changes);
    assert_eq!(told.lines(), ["out 01 02, in 00 00", "out 03, in 00"]);
    let long = SpiParams { pause: Some(Nanos::new(5_000)), ..SpiParams::default() };
    let told = decode(long, (ALL & !(1 << CS), None), &bus.changes);
    assert_eq!(told.lines(), ["out 01 02 03, in 00 00 00"]);
}

#[test]
fn chip_select_may_be_active_high() {
    let mut bus = one(SpiMode::Mode0);
    for (_, levels) in &mut bus.changes {
        *levels = levels.with(CS, levels.of(CS).map(|level| !level));
    }
    let told = decode(SpiParams { cs_active_high: true, ..SpiParams::default() }, (ALL, None), &bus.changes);
    assert_eq!(told.lines(), ["out 9F 00, in FF EF"]);
}

#[test]
fn an_unknown_level_gives_unknown_bits() {
    let mut bus = Bus::new(SpiMode::Mode0);
    bus.select(true);
    bus.bits(4, 0xF0, 0xF0);
    bus.set(MISO, None);
    bus.bits(8, 0x00, 0x00);
    bus.select(false);
    // the line is known again once it is driven
    let told = decode(SpiParams::default(), (ALL, None), &bus.changes);
    assert_eq!(told.lines(), ["out F0 00(4 bits), in F0 00(4 bits)"]);
    let mut bus = Bus::new(SpiMode::Mode0);
    bus.select(true);
    bus.bits(3, 0xE0, 0xE0);
    bus.now += HALF / 2;
    bus.set(SCK, None);
    bus.now += HALF / 2;
    bus.set(SCK, Some(false));
    bus.bits(5, 0xFF, 0xFF);
    bus.select(false);
    let told = decode(SpiParams::default(), (ALL, None), &bus.changes);
    assert_eq!(told.lines(), ["out xF, in xF"], "the bit after the unknown clock");
}

#[test]
fn a_gap_ends_a_transfer_and_the_rest_is_a_part() {
    let mut bus = Bus::new(SpiMode::Mode0);
    bus.select(true);
    bus.bytes(&[0x11], &[0x22]);
    let head = (BASE, ALL, None);
    let state = |at, levels: sw_lines::Levels| LineStep::Level { at, value: levels.value(), other: levels.unknown() };
    let mut items = vec![
        encode(head, &[], Some(state(0, bus.changes[0].1))),
        encode(head, &bus.changes[1..], None),
    ];
    let from = bus.now + 10;
    bus.now += 5_000;
    items.push(encode(head, &[], Some(LineStep::Gap { from, to: bus.now })));
    items.push(encode(head, &[], Some(state(bus.now, bus.levels))));
    let mut rest = Bus { changes: vec![(bus.now, bus.levels)], ..bus.clone() };
    rest.now += HALF;
    rest.bytes(&[0x33], &[0x44]);
    rest.select(false);
    items.push(encode(head, &rest.changes[1..], None));
    let told = run(SpiParams::default(), &items);
    assert_eq!(told.lines(), ["out 11, in 22: its end is not recorded", "out 33, in 44"]);
    assert_eq!((told.transfers[0].part, told.transfers[1].part), (SpiPart::Whole, SpiPart::Last));
}

#[test]
fn a_long_transfer_goes_on_in_the_next_item() {
    let mut bus = Bus::new(SpiMode::Mode0);
    let bytes: Vec<u8> = (0..1_100_u32).map(|nth| nth.to_le_bytes()[0]).collect();
    bus.select(true);
    bus.bytes(&bytes, &bytes);
    bus.select(false);
    let told = decode(SpiParams::default(), (ALL, None), &bus.changes);
    let parts: Vec<_> = told.transfers.iter().map(|transfer| (transfer.part, transfer.words.len())).collect();
    assert_eq!(parts, [(SpiPart::First, 512), (SpiPart::Middle, 512), (SpiPart::Last, 76)]);
    let words = told.transfers.iter().flat_map(|transfer| transfer.words.iter());
    let read: Vec<u8> = words.map(|word| word.mosi.expect("watched").value.to_le_bytes()[0]).collect();
    assert_eq!(read, bytes);
}

#[test]
fn a_transfer_open_at_the_end_is_written_as_it_is() {
    let mut bus = Bus::new(SpiMode::Mode0);
    bus.select(true);
    bus.bytes(&[0x11], &[0x22]);
    let told = decode(SpiParams::default(), (ALL, None), &bus.changes);
    assert_eq!(told.transfers[0].outcome, SpiOutcomeOwned::Lost);
}
