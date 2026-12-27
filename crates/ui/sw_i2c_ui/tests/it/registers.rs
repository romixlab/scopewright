//! The registers of the picked chip in the tile over the fake bus: by name for a chip with a map, as a grid for one
//! without (I2C-3).

use crate::{Bench, CHIP, MONITOR, at, click, disabled, is_there, open, pick_register, scroll_and_click, shown, type_in, until_there};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_i2c_ui::BusTile;
use sw_panel_testkit::until;

/// The id of the app's map of the battery monitor.
const MAP: &str = "bq769x2";
/// An address without a chip.
const NOBODY: u8 = 0x50;

/// The tile with the chip at `address` picked, its map that of the battery monitor.
fn registers_of(bench: &Bench, address: u8) -> Harness<'static, BusTile> {
    let mut h = open(bench, vec2(1100.0, 1800.0));
    until(&mut h, "a bus to send to", |h| h.state().bus().state().is_on());
    pick(&mut h, address, Some(MAP));
    until_there(&mut h, "Filter of the registers");
    h
}

/// Picks the chip at `address` and gives it the map `map`.
fn pick(h: &mut Harness<'_, BusTile>, address: u8, map: Option<&str>) {
    let bus = h.state_mut().bus_mut();
    bus.change_file(|file| file.chip_mut(at(address)).map = map.map(str::to_owned))
        .expect("the file is read");
    bus.pick(Some(at(address)));
    h.run_steps(2);
}

/// Draws until the control `label` shows `text`.
fn until_shown(h: &mut Harness<'_, BusTile>, label: &str, text: &str) {
    until(h, text, |h| shown(h, label) == text);
}

#[test]
fn a_new_tile_has_no_chip_no_register_and_no_address() {
    let bench = Bench::new();
    let mut h = open(&bench, vec2(1100.0, 1800.0));
    until(&mut h, "a bus to send to", |h| h.state().bus().state().is_on());
    assert_eq!(h.state().bus().picked(), None);
    assert_eq!(shown(&h, "Address of the transaction"), "", "no address is assumed");
    assert!(!is_there(&h, "Read all"), "there is no register to read");
    assert!(!is_there(&h, "Read the registers"));
    assert_eq!(bench.device.i2cs()[0].steps(), [], "nothing was sent");
}

#[test]
fn a_register_shows_its_value_once_it_was_read() {
    let bench = Bench::new();
    let mut h = registers_of(&bench, MONITOR);
    pick_register(&mut h, "Cells", "Cell 1 Voltage");
    assert_eq!(shown(&h, "Cell 1 Voltage value"), "– V", "nothing was read yet");
    click(&mut h, "Read");
    until_shown(&mut h, "Cell 1 Voltage value", "3.700 V");
    assert_eq!(shown(&h, "Raw value"), "0x0e74");
    assert!(disabled(&h, "Write"), "the chip only lets a cell's voltage be read");
    until_there(&mut h, "Last 1: 0x08 W 14 R ×2");
}

#[test]
fn a_bit_is_written_to_the_chip_and_read_back() {
    let bench = Bench::new();
    let mut h = registers_of(&bench, MONITOR);
    pick_register(&mut h, "Alarm", "Alarm Enable");
    assert!(disabled(&h, "CB"), "a change starts from a value read");
    click(&mut h, "Read");
    until_shown(&mut h, "Raw value", "0xf800");
    click(&mut h, "CB");
    assert_eq!(shown(&h, "New value"), "0xf804");
    assert_eq!(shown(&h, "Raw value"), "0xf800", "not written yet");
    click(&mut h, "Write");
    until_shown(&mut h, "Raw value", "0xf804");
    let registers = bench.device.i2cs()[0].registers(MONITOR).expect("the chip");
    assert_eq!(registers[0x66..0x68], [0x04, 0xf8]);
    assert!(disabled(&h, "Write"), "nothing is left to write");
}

#[test]
fn a_chip_that_is_not_there_refuses_with_the_reason_of_the_bus() {
    let bench = Bench::new();
    let mut h = registers_of(&bench, NOBODY);
    pick_register(&mut h, "Cells", "Cell 1 Voltage");
    click(&mut h, "Read");
    until_there(&mut h, "Refused: not read: NACK on the address");
}

#[test]
fn read_all_reads_every_register() {
    let bench = Bench::new();
    let mut h = registers_of(&bench, MONITOR);
    click(&mut h, "Read all");
    until(&mut h, "all were read", |h| !disabled(h, "Read all"));
    assert_eq!(shown(&h, "Cell 1 Voltage value"), "3.700 V");
    assert_eq!(shown(&h, "Alarm Enable value"), "0xf800");
}

#[test]
fn a_register_is_as_wide_as_the_list_under_its_group() {
    let bench = Bench::new();
    let mut h = registers_of(&bench, MONITOR);
    scroll_and_click(&mut h, "Cells");
    let row = |label: &str| h.get_by_label(label).rect();
    let (cell, other, value) = (row("Cell 1 Voltage"), row("Cell 2 Voltage"), row("Cell 1 Voltage value"));
    assert_eq!((cell.left(), cell.right()), (other.left(), other.right()), "the rows share their edges");
    assert!(cell.contains_rect(value), "the value is on its row");
    assert!(row("Cells").bottom() <= cell.top(), "under the name of its group");
}

#[test]
fn another_chip_or_map_starts_with_nothing_read() {
    let bench = Bench::new();
    let mut h = registers_of(&bench, MONITOR);
    pick_register(&mut h, "Cells", "Cell 1 Voltage");
    click(&mut h, "Read");
    until_shown(&mut h, "Cell 1 Voltage value", "3.700 V");
    pick(&mut h, NOBODY, Some(MAP));
    until_there(&mut h, "Filter of the registers");
    assert!(
        !is_there(&h, "Cell 1 Voltage value"),
        "another chip: its groups are folded, as nothing of it was read"
    );
    scroll_and_click(&mut h, "Cells");
    assert_eq!(shown(&h, "Cell 1 Voltage value"), "– V");
    assert!(!is_there(&h, "Raw value"), "and none of its registers is picked");

    pick(&mut h, CHIP, None);
    assert!(!is_there(&h, "Read all"), "a chip without a map");
    assert!(is_there(&h, "Read the registers"), "shows the grid");
    pick(&mut h, MONITOR, Some(MAP));
    until_there(&mut h, "Filter of the registers");
    assert!(!is_there(&h, "Read the registers"), "and one with a map does not");
    scroll_and_click(&mut h, "Cells");
    assert_eq!(shown(&h, "Cell 1 Voltage value"), "– V", "it may be another chip by now");
}

#[test]
fn a_map_that_cannot_be_read_says_so() {
    let bench = Bench::new();
    let mut h = open(&bench, vec2(1100.0, 1800.0));
    pick(&mut h, MONITOR, Some("nowhere"));
    until(&mut h, "the reason", |h| {
        h.query_by_label_contains("The register map nowhere cannot be read").is_some()
    });
    assert!(disabled(&h, "Read all"), "there is nothing to read by");
}

#[test]
fn a_bus_that_is_off_keeps_what_was_read_and_reads_nothing() {
    let bench = Bench::new();
    let mut h = registers_of(&bench, MONITOR);
    pick_register(&mut h, "Cells", "Cell 1 Voltage");
    click(&mut h, "Read");
    until_shown(&mut h, "Cell 1 Voltage value", "3.700 V");
    // the fake is on from the start until it is told that it can be off
    bench.device.i2cs()[0].start_off();
    let off = sw_i2c::control::BusRequest::Configure(sw_i2c::control::off());
    h.state_mut().bus_mut().ask(off).expect("room for one");
    until(&mut h, "the bus off", |h| !h.state().bus().state().is_on());
    h.run_steps(2);
    assert_eq!(shown(&h, "Cell 1 Voltage value"), "3.700 V");
    assert!(disabled(&h, "Read all"));
    assert!(disabled(&h, "Read"));
}

/// Adds the chip at `address` by hand, gives it the map of the battery monitor and reads its first cell.
fn read_by_name(h: &mut Harness<'_, BusTile>, address: &str) {
    click(h, "Add a chip");
    type_in(h, "Address of a chip to add", address);
    click(h, "Add");
    click(h, "Map");
    click(h, &format!("Map {MAP}"));
    until_there(h, "Filter of the registers");
    pick_register(h, "Cells", "Cell 1 Voltage");
    click(h, "Read");
    until_shown(h, "Cell 1 Voltage value", "3.700 V");
}

#[test]
fn registers_by_name_at_an_address_of_ten_bits() {
    let bench = Bench::new();
    let bus = &bench.device.i2cs()[0];
    let registers = bus.registers(MONITOR).expect("the monitor");
    // the number of the battery monitor, which is another chip on 7 bits
    bus.add_ten_bit_chip(MONITOR.into(), &registers);
    let mut h = open(&bench, vec2(1100.0, 1800.0));
    until(&mut h, "a bus to send to", |h| h.state().bus().state().is_on());
    read_by_name(&mut h, "0x008");
    assert!(h.query_by_label_contains("Last 1: 0x008 W 14").is_some(), "on 10 bits");
    assert!(disabled(&h, "100 ms"), "a timer reads usual addresses only");

    pick_register(&mut h, "Alarm", "Alarm Enable");
    click(&mut h, "Read");
    until_shown(&mut h, "Raw value", "0xf800");
    click(&mut h, "CB");
    click(&mut h, "Write");
    until_shown(&mut h, "Raw value", "0xf804");
    let of_ten = bench.device.i2cs()[0].ten_bit_registers(MONITOR.into()).expect("the chip");
    assert_eq!(of_ten[0x66..0x68], [0x04, 0xf8]);
    let of_seven = bench.device.i2cs()[0].registers(MONITOR).expect("the monitor");
    assert_eq!(of_seven[0x66..0x68], [0x00, 0xf8], "the chip with the same number on 7 bits is left alone");

    until(&mut h, "the file kept", |h| !h.state().bus().is_file_unkept());
    let again = open(&bench, vec2(1100.0, 1800.0));
    assert!(is_there(&again, "On the wires: 0x008"), "it is kept in the project");
}

#[test]
fn registers_by_name_at_a_reserved_address() {
    for (address, text) in [(0x07, "0x07"), (0x78, "0x78")] {
        let bench = Bench::new();
        let bus = &bench.device.i2cs()[0];
        bus.add_chip(address, &bus.registers(MONITOR).expect("the monitor"));
        let mut h = open(&bench, vec2(1100.0, 1800.0));
        until(&mut h, "a bus to send to", |h| h.state().bus().state().is_on());
        read_by_name(&mut h, text);
        assert!(disabled(&h, "100 ms"), "a timer reads usual addresses only");
    }
}

#[test]
fn a_filter_finds_a_register_by_its_name_or_address() {
    let bench = Bench::new();
    let mut h = registers_of(&bench, MONITOR);
    assert!(!is_there(&h, "Alarm Enable"), "a group nothing was read of is folded");
    for wanted in ["alarm en", "0x66"] {
        type_in(&mut h, "Filter of the registers", wanted);
        assert!(is_there(&h, "Alarm Enable"), "{wanted}");
        assert!(!is_there(&h, "Cells"), "{wanted}: a group without one is left out");
    }
    type_in(&mut h, "Filter of the registers", "nothing like it");
    assert!(is_there(&h, "No register has this name or address."));
}
