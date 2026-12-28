//! The plain grid of a chip without a map (I2C-5): a range read from a click, changes marked, bytes as numbers, and a
//! named stretch that becomes a register of a map of one's own.

use crate::{BUS, Bench, CHIP, ROLE, at};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use sw_api::sw_library_api::Library as _;
use sw_device_panels::PanelApi;
use sw_fake_device::I2cStep;
use sw_i2c_ui::{BusState, BusTile, TileBus};
use sw_panel_testkit::until;
use sw_regmap::{ByteOrder, RegisterWidth};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// An address of [BUS] where no chip answers.
const NOBODY: u8 = 0x50;

/// The tile of [BUS], which is on, with the chip at `address` picked.
fn tile(bench: &Bench, address: u8) -> Harness<'static, BusTile> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let pins = PanelApi::on(&bench.commands, runtime.clone());
    let tile = BusTile::new(bench.api.clone().promises(runtime), pins, ROLE, BUS).expect("a bus");
    let mut h = sw_ui_testkit::settled(vec2(1000.0, 900.0), manual, BusTile::ui, tile);
    ve_theme::setup(&h.ctx);
    until_bus(&mut h, "the bus and its file", |bus| bus.state() != BusState::Reading && bus.file().is_some());
    h.state_mut().bus_mut().pick(Some(at(address)));
    h.run_steps(2);
    h
}

fn until_bus(h: &mut Harness<'_, BusTile>, what: &str, done: impl Fn(&TileBus) -> bool) {
    until(h, what, |h| done(h.state().bus()));
}

/// Clicks the one control named `label`.
fn click(h: &mut Harness<'_, BusTile>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
}

/// Types `text` in place of what the field `label` holds.
fn type_in(h: &mut Harness<'_, BusTile>, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
}

/// Reads the range from `first` to `last` and waits for its end.
fn read(h: &mut Harness<'_, BusTile>, first: &str, last: &str) {
    type_in(h, "First register", first);
    type_in(h, "Last register", last);
    h.get_by_label("Read the registers").click();
    until(h, "the read begun", |h| h.query_by_label("Stop reading the registers").is_some());
    until(h, "the read over", |h| h.query_by_label("Read the registers").is_some());
}

/// What the control named `label` shows.
fn shown(h: &Harness<'_, BusTile>, label: &str) -> String {
    h.get_by_label(label).accesskit_node().value().unwrap_or_default()
}

fn disabled(h: &Harness<'_, BusTile>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// How many transactions the bus was asked for.
fn transfers(bench: &Bench) -> usize {
    let steps = bench.device.i2cs()[0].steps();
    steps.iter().filter(|step| matches!(step, I2cStep::Transfer(_))).count()
}

/// Gives [CHIP] the registers of a motion sensor: WHO_AM_I `who`, and an acceleration of -2 at 0x3B.
fn sensor(bench: &Bench, who: u8) {
    let mut registers = [0u8; 0x80];
    registers[0x75] = who;
    registers[0x3b..0x3d].copy_from_slice(&(-2_i16).to_be_bytes());
    bench.device.i2cs()[0].add_chip(CHIP, &registers);
}

#[test]
fn a_range_is_read_only_from_a_click() {
    let bench = Bench::new();
    let mut h = tile(&bench, CHIP);
    assert_eq!(transfers(&bench), 0, "a picked chip is not read by itself");
    assert_eq!(shown(&h, "Register 0x75"), "–");
    assert!(disabled(&h, "Register 0x75"), "nothing to pick yet");

    read(&mut h, "00", "7F");
    assert_eq!(transfers(&bench), 1, "one read brings all the bus can");
    assert_eq!(shown(&h, "Register 0x75"), "71");
    assert_eq!(shown(&h, "Register 0x00"), "00");
    assert!(h.query_by_label("0 changed").is_some(), "there was no read before");
}

#[test]
fn bytes_that_changed_since_the_read_before_are_marked() {
    let bench = Bench::new();
    let mut h = tile(&bench, CHIP);
    read(&mut h, "70", "7F");
    sensor(&bench, 0x72);
    read(&mut h, "70", "7F");
    assert_eq!(shown(&h, "Register 0x75"), "72, changed from 71");
    assert_eq!(shown(&h, "Register 0x74"), "00");
    assert!(h.query_by_label("1 changed").is_some());
    read(&mut h, "70", "7F");
    assert_eq!(shown(&h, "Register 0x75"), "72", "the same twice is no change");
}

#[test]
fn a_read_that_fails_leaves_its_cells_empty_and_says_why() {
    let bench = Bench::new();
    let mut h = tile(&bench, NOBODY);
    read(&mut h, "00", "0F");
    assert_eq!(shown(&h, "Register 0x00"), "–");
    assert!(disabled(&h, "Register 0x00"));
    assert!(h.query_by_label("Not all read: NACK on the address").is_some());
}

#[test]
fn a_range_that_is_none_or_a_bus_that_is_off_cannot_be_read() {
    let bench = Bench::new();
    let mut h = tile(&bench, CHIP);
    type_in(&mut h, "Last register", "xy");
    assert!(disabled(&h, "Read the registers"));
    type_in(&mut h, "Last register", "7F");
    assert!(!disabled(&h, "Read the registers"));

    let bench = Bench::new();
    bench.device.i2cs()[0].start_off();
    let h = tile(&bench, CHIP);
    assert!(disabled(&h, "Read the registers"), "the bus is off");
}

#[test]
fn a_chip_of_two_bytes_for_each_address_is_read_register_by_register() {
    let bench = Bench::new();
    let mut h = tile(&bench, CHIP);
    click(&mut h, "2 bytes each");
    until_bus(&mut h, "the choice kept", |bus| !bus.is_file_unkept());
    let kept = h.state().bus().file().and_then(|file| file.chip(at(CHIP))).map(|chip| chip.width);
    assert_eq!(kept, Some(RegisterWidth::Two));
    read(&mut h, "74", "75");
    assert_eq!(transfers(&bench), 2);
    // the fake's chip counts bytes, so the second byte is the next register's
    assert_eq!(shown(&h, "Register 0x74"), "00 71");
    assert_eq!(shown(&h, "Register 0x75"), "71 00");
}

#[test]
fn the_first_and_the_last_of_a_stretch_show_as_numbers() {
    let bench = Bench::new();
    sensor(&bench, 0x71);
    let mut h = tile(&bench, CHIP);
    read(&mut h, "30", "3F");
    click(&mut h, "Register 0x3B");
    assert_eq!(shown(&h, "High byte first, signed"), "-1", "one byte");
    click(&mut h, "Register 0x3C");
    assert_eq!(shown(&h, "Picked registers"), "0x3B to 0x3C");
    assert_eq!(shown(&h, "High byte first, unsigned"), "65534");
    assert_eq!(shown(&h, "High byte first, signed"), "-2");
    assert_eq!(shown(&h, "Low byte first, unsigned"), "65279");
    assert_eq!(shown(&h, "Low byte first, signed"), "-257");
}

#[test]
fn a_chip_with_a_map_has_no_plain_grid() {
    let bench = Bench::new();
    let mut h = tile(&bench, CHIP);
    let give = |file: &mut sw_i2c::bench::BusFile| file.chip_mut(at(CHIP)).map = Some("bq769x2".to_owned());
    h.state_mut().bus_mut().change_file(give).expect("the file is read");
    h.run_steps(2);
    assert!(h.query_by_label("Read the registers").is_none());
}

/// Needs the reader of map files and the list of the project's maps.
#[test]
fn a_named_stretch_becomes_a_map_that_the_chip_has() {
    let bench = Bench::new();
    sensor(&bench, 0x71);
    let mut h = tile(&bench, CHIP);
    read(&mut h, "30", "3F");
    click(&mut h, "Register 0x3B");
    click(&mut h, "Register 0x3C");
    assert!(disabled(&h, "Add to my map"), "it has no name yet");
    click(&mut h, "Signed");
    type_in(&mut h, "Divisor", "4");
    type_in(&mut h, "Unit", "mg");
    assert_eq!(shown(&h, "Reads as"), "-0.50 mg");
    type_in(&mut h, "Name of the register", "Accel X");
    type_in(&mut h, "Name of the map", "My motion sensor");
    click(&mut h, "Add to my map");
    let map_of = |bus: &TileBus| bus.file().and_then(|file| file.chip(at(CHIP))?.map.clone());
    until_bus(&mut h, "the map of the chip", |bus| map_of(bus).as_deref() == Some("my-motion-sensor"));

    let id = MaxLen::new("my-motion-sensor".to_owned()).expect("short");
    let page = block_on(bench.api.library().regmap(&CallContext::local(), id, None)).expect("the library has it");
    let map = sw_i2c::chip_map(&[page]).expect("a map");
    let register = map.named("Accel X").expect("the name");
    assert_eq!((register.address, register.width, register.order), (0x3b, RegisterWidth::Two, ByteOrder::HighFirst));
    assert_eq!(register.text(0xfffe), "-0.50 mg");
}

/// Needs the reader of map files and the list of the project's maps.
#[test]
fn the_grid_carries_the_names_and_refuses_one_that_is_taken() {
    let bench = Bench::new();
    let mut h = tile(&bench, CHIP);
    read(&mut h, "70", "7F");
    click(&mut h, "Register 0x75");
    type_in(&mut h, "Name of the register", "WHO_AM_I");
    click(&mut h, "Add to my map");
    let has_map = |bus: &TileBus| bus.file().and_then(|file| file.chip(at(CHIP))).is_some_and(|chip| chip.map.is_some());
    until_bus(&mut h, "the map of the chip", has_map);
    until_bus(&mut h, "the map listed", |bus| {
        bus.maps().is_ok_and(|maps| maps.iter().any(|map| map.id.as_str() == "chip-0x68"))
    });

    let plain = |file: &mut sw_i2c::bench::BusFile| file.chip_mut(at(CHIP)).map = None;
    h.state_mut().bus_mut().change_file(plain).expect("the file is read");
    until(&mut h, "the map read again", |h| h.query_by_label("1 register").is_some());
    assert_eq!(shown(&h, "Register 0x75"), "71", "what was read is still there");
    type_in(&mut h, "Name of the register", "Other");
    assert!(disabled(&h, "Add to my map"), "the byte has a name already");
    click(&mut h, "Register 0x74");
    click(&mut h, "Register 0x74");
    assert!(!disabled(&h, "Add to my map"), "the one beside it has none");
    type_in(&mut h, "Name of the register", "WHO_AM_I");
    assert!(disabled(&h, "Add to my map"), "the name is taken");
}
