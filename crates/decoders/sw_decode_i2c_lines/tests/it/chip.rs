//! A decoder of a chip fed the calls read off the lines, as it is fed those of a bus's track.

use crate::made::{Bus, Told, decode, from, to};
use sw_decode_api::{Decoded, Input};
use sw_decode_bq769x2::{DECODER, TRANSACTIONS};
use sw_decode_i2c_lines::I2cParams;
use sw_items::registers::RegisterAccess;
use ww_api::prelude::*;

/// The address of the battery monitor.
const CHIP: u8 = 0x08;

/// What the monitor's decoder says of `told`: the name of each register, its text and what was wrong.
fn accesses(told: &Told) -> Vec<(String, String, String)> {
    let mut decoder = DECODER.make(&DECODER.params().initial).expect("its own parameters");
    let mut out: Vec<Decoded> = Vec::new();
    for call in &told.items {
        let input = Input { port: &TRANSACTIONS.name, span: call.span, item: &call.item };
        decoder.feed(input, &mut out).expect("a call");
    }
    decoder.finish(&mut out);
    let read = |decoded: &Decoded| {
        let access = RegisterAccess::from_ww_bytes(&decoded.item).expect("an access");
        let name = access.name.as_ref().map(|text| (**text).to_owned()).unwrap_or_default();
        let text = access.text.as_ref().map(|text| (**text).to_owned()).unwrap_or_default();
        let problem = access.problem.as_ref().map(|text| (**text).to_owned()).unwrap_or_default();
        (name, text, problem)
    };
    out.iter().map(read).collect()
}

#[test]
fn a_battery_monitor_is_read_off_the_lines() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(CHIP), 0x14]);
    bus.start();
    bus.bytes(&[from(CHIP)]);
    bus.read(&[0x74, 0x0E]);
    bus.stop();
    // another chip on the bus
    bus.start();
    bus.bytes(&[to(0x50), 0x14]);
    bus.stop();
    let told = decode(I2cParams::default(), None, &bus.changes);
    let expected = ("Cell 1 Voltage".to_owned(), "3.700 V".to_owned(), String::new());
    assert_eq!(accesses(&told), [expected]);
}

#[test]
fn a_refused_call_is_a_problem_of_its_own_chip_alone() {
    let mut bus = Bus::new();
    for chip in [CHIP, 0x50] {
        bus.start();
        bus.byte(to(chip), false);
        bus.stop();
    }
    let told = decode(I2cParams::default(), None, &bus.changes);
    let problems: Vec<String> = accesses(&told).into_iter().map(|(_, _, problem)| problem).collect();
    assert_eq!(problems, ["the chip did not answer"]);
}
