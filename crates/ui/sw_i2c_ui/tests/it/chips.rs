//! The chips of a bus over the fake bus: what each may be, its check, its name, one added by hand, and its register map
//! (I2C-4, I2C-5).

use crate::{BUS, Bench, CHIP, MONITOR, ROLE, at};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::{Data as _, NewPartOwned, PART_BYTES_MAX, PartContentOwned};
use sw_api::sw_library_api::{Library as _, RegmapOrigin};
use sw_device_panels::PanelApi;
use sw_fake_device::I2cStep;
use sw_i2c::bench::BusFile;
use sw_i2c::control::{self, BusRequest, SPEED_PRESET};
use sw_i2c_ui::{BusState, BusTile, TileBus};
use sw_panel_testkit::{texts, until};
use sw_regmap::{ChipMap, MAPS};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// Where the answer to DEVICE_NUMBER stands in [MONITOR], and what a BQ76952 has there.
const NUMBER: (usize, [u8; 2]) = (0x40, [0x95, 0x76]);
/// A chip that answers no scan, as it is not there.
const ADDED: &str = "0x4a";

/// The tile of [BUS], its bus and its file read.
fn open(bench: &Bench) -> Harness<'static, BusTile> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let pins = PanelApi::on(&bench.commands, runtime.clone());
    let tile = BusTile::new(bench.api.clone().promises(runtime), pins, ROLE, BUS).expect("a bus");
    let mut h = sw_ui_testkit::settled(vec2(900.0, 1600.0), manual, BusTile::ui, tile);
    until_bus(&mut h, "the bus and its file", |bus| bus.state() != BusState::Reading && bus.file().is_some());
    h
}

/// [open], with the bus turned on and scanned.
fn scanned(bench: &Bench) -> Harness<'static, BusTile> {
    let mut h = open(bench);
    let on = BusRequest::Configure(control::on(SPEED_PRESET, None));
    for request in [on, BusRequest::Scan] {
        let ticket = h.state_mut().bus_mut().ask(request).expect("room for one");
        until_bus(&mut h, "the answer", |bus| bus.answer(ticket).is_some());
    }
    // what may sit at each address is read once the chips are drawn
    until(&mut h, "the usual chips of both", |h| {
        texts(h).iter().filter(|line| line.starts_with("may be ")).count() >= 2
    });
    h
}

fn until_bus(h: &mut Harness<'_, BusTile>, what: &str, done: impl Fn(&TileBus) -> bool) {
    until(h, what, |h| done(h.state().bus()));
}

/// Whether a line of the window is `text`.
fn shows(h: &Harness<'_, BusTile>, text: &str) -> bool {
    texts(h).iter().any(|line| line == text)
}

/// Whether a line of the window has `text` in it.
fn mentions(h: &Harness<'_, BusTile>, text: &str) -> bool {
    texts(h).iter().any(|line| line.contains(text))
}

fn click(h: &mut Harness<'_, BusTile>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

fn is_off(h: &Harness<'_, BusTile>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Types `text` into the field `label`, which holds nothing yet.
fn type_in(h: &mut Harness<'_, BusTile>, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
}

fn until_kept(h: &mut Harness<'_, BusTile>) {
    until_bus(h, "the file kept", |bus| !bus.is_file_unkept());
    assert_eq!(h.state().bus().file_failure(), None);
}

fn file(h: &Harness<'_, BusTile>) -> BusFile {
    h.state().bus().file().expect("read").clone()
}

/// The id of the map chosen for the chip at `address`.
fn map_of(h: &Harness<'_, BusTile>, address: u8) -> Option<String> {
    file(h).chip(at(address))?.map.clone()
}

/// How often something was sent to a chip of [BUS].
fn transfers(bench: &Bench) -> usize {
    let steps = bench.device.i2cs()[0].steps();
    steps.iter().filter(|step| matches!(step, I2cStep::Transfer(_))).count()
}

/// Makes [MONITOR] answer DEVICE_NUMBER as a BQ76952 does.
fn number_the_monitor(bench: &Bench) {
    let bus = &bench.device.i2cs()[0];
    let mut registers = bus.registers(MONITOR).expect("the monitor");
    let (at, number) = NUMBER;
    registers[at..at + number.len()].copy_from_slice(&number);
    bus.add_chip(MONITOR, &registers);
}

/// A map file of the map `id` of `chip`, with the registers of the app's own map.
fn map_file(id: &'static str, chip: &'static str) -> String {
    let map = ChipMap { id: id.into(), chip: chip.into(), ..ChipMap::from(MAPS[0]) };
    sw_regmap::file::text(&map).expect("a map")
}

/// Puts `text` into the project at `path`.
fn put(bench: &Bench, path: &str, text: &str) {
    let mut parts = text.as_bytes().chunks(PART_BYTES_MAX).peekable();
    let mut at = 0;
    while let Some(part) = parts.next() {
        let new = NewPartOwned {
            path: DataPathOwned(MaxLen::new(path.to_owned()).expect("short")),
            at: Bytes::new(at),
            content: PartContentOwned::Bytes(MaxLen::new(part.to_vec()).expect("one part")),
            is_last: parts.peek().is_none(),
            replace: true,
            whole: (at == 0).then_some(Bytes::new(text.len() as u64)),
        };
        at = block_on(bench.api.data().put_file(&bench.api.cx(), new)).expect("put in").get();
    }
}

/// Keeps `text` on this PC as the map file `name`.
fn keep_on_pc(bench: &Bench, name: &str, text: &str) {
    let folder = bench.root.path().join("library/files/regmaps");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join(name), text).expect("written");
}

#[test]
fn a_chip_found_may_be_what_its_address_says_and_is_not_asked() {
    let bench = Bench::new();
    let mut h = scanned(&bench);
    assert!(shows(&h, "2 chips answered"));
    assert!(shows(&h, "may be InvenSense MPU-6050, Maxim DS1307, NXP PCA9685"), "0x68");
    assert!(!shows(&h, "checked"));
    assert_eq!(transfers(&bench), 0, "nothing is sent before a click");
    click(&mut h, "Chip 0x68");
    assert!(is_off(&h, "Check 0x68"), "no map says how a chip of this address is told");
}

#[test]
fn the_picked_chip_lists_every_chip_of_its_address() {
    let bench = Bench::new();
    let mut h = scanned(&bench);
    click(&mut h, "Chip 0x08");
    assert_eq!(h.state().bus().picked(), Some(at(MONITOR)));
    until(&mut h, "the names", |h| shows(h, "may be TI BQ76952, TI BQ76920, TI BQ76942"));
    assert_eq!(transfers(&bench), 0);
}

#[test]
fn a_check_that_fits_makes_the_chip_checked_and_gives_it_its_map() {
    let bench = Bench::new();
    number_the_monitor(&bench);
    let mut h = scanned(&bench);
    click(&mut h, "Chip 0x08");
    click(&mut h, "Check 0x08");
    until(&mut h, "the check", |h| shows(h, "checked"));
    let registers = bench.device.i2cs()[0].registers(MONITOR).expect("the monitor");
    assert_eq!(registers[0x3e..0x40], [0x01, 0x00], "the subcommand DEVICE_NUMBER was written");
    assert_eq!(transfers(&bench), 2, "the question and the read of its answer");
    assert_eq!(map_of(&h, MONITOR).as_deref(), Some("bq769x2"));
    until_kept(&mut h);

    let again = open(&bench);
    assert!(!shows(&again, "checked"), "what a check found is not kept");
}

#[test]
fn a_check_that_does_not_fit_says_what_came_back() {
    let bench = Bench::new();
    let mut h = scanned(&bench);
    click(&mut h, "Chip 0x08");
    click(&mut h, "Check 0x08");
    until(&mut h, "the check", |h| shows(h, "does not fit"));
    assert!(mentions(&h, "0x08 is not checked as TI BQ76952: 00 00 came back, not 95 76"));
    assert!(!shows(&h, "checked"));
    assert_eq!(map_of(&h, MONITOR), None, "a guess gives no map");
    assert!(!is_off(&h, "Check 0x08"), "it can be checked again");
}

#[test]
fn a_check_of_a_chip_that_is_not_there_says_the_nack() {
    let bench = Bench::new();
    let mut h = scanned(&bench);
    click(&mut h, "Add a chip");
    type_in(&mut h, "Address of a chip to add", ADDED);
    click(&mut h, "Add");
    click(&mut h, "Map");
    click(&mut h, "Map bq769x2");
    click(&mut h, "Check 0x4a");
    until(&mut h, "the check", |h| shows(h, "does not fit"));
    assert!(mentions(&h, "0x4a is not checked as TI BQ76952: NACK on the address"));
}

#[test]
fn the_buttons_of_a_chip_stay_in_place_while_its_map_is_read() {
    let bench = Bench::new();
    let mut h = scanned(&bench);
    click(&mut h, "Chip 0x68");
    click(&mut h, "Map");
    h.get_by_label("Map bq769x2").click();
    until(&mut h, "the map chosen", |h| !shows(h, "A map for 0x68"));
    h.step();
    let before = h.get_by_label("Check 0x68").rect();
    assert!(shows(&h, "Read all"), "in its place before the map is read");
    until(&mut h, "the map read", |h| !is_off(h, "Read all"));
    assert_eq!(h.get_by_label("Check 0x68").rect(), before, "a click on it goes where it was aimed");
}

#[test]
fn a_chip_is_added_by_hand_removed_and_put_back() {
    let bench = Bench::new();
    let mut h = open(&bench);
    assert!(!shows(&h, "Put the chip back"), "none was removed");
    click(&mut h, "Add a chip");
    assert!(is_off(&h, "Add"), "no address yet");
    type_in(&mut h, "Address of a chip to add", "0x80");
    assert!(is_off(&h, "Add"), "no address of 7 bits");

    let mut h = open(&bench);
    click(&mut h, "Add a chip");
    type_in(&mut h, "Address of a chip to add", ADDED);
    click(&mut h, "Add");
    assert_eq!(h.state().bus().picked(), Some(at(0x4a)));
    assert!(shows(&h, "kept in the project"));
    type_in(&mut h, "Name of 0x4a", "board temperature");
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    until_kept(&mut h);
    let named = |file: &BusFile| file.chip(at(0x4a)).map(|chip| chip.name.clone());
    assert_eq!(named(&file(&open(&bench))).as_deref(), Some("board temperature"), "kept for the next tile");

    click(&mut h, "Remove 0x4a");
    assert_eq!(named(&file(&h)), None);
    click(&mut h, "Put the chip back");
    assert_eq!(named(&file(&h)).as_deref(), Some("board temperature"));
    assert_eq!(bench.device.i2cs()[0].steps(), [], "nothing was asked of the bus");
}

#[test]
fn a_map_is_chosen_and_plain_registers_take_it_away() {
    let bench = Bench::new();
    let mut h = scanned(&bench);
    assert!(!shows(&h, "Map"), "no chip is picked");
    click(&mut h, "Chip 0x68");
    assert!(shows(&h, "Plain registers"));
    click(&mut h, "Map");
    for group in ["A map for 0x68", "In the app", "In this project", "On this PC", "Without a map"] {
        assert!(shows(&h, group), "{group}");
    }
    click(&mut h, "Back");
    assert_eq!(map_of(&h, CHIP), None, "nothing changed");

    click(&mut h, "Map");
    click(&mut h, "Map bq769x2");
    assert_eq!(map_of(&h, CHIP).as_deref(), Some("bq769x2"));
    assert!(!shows(&h, "A map for 0x68"), "the choice is closed");
    assert!(!shows(&h, "Plain registers"));
    until_kept(&mut h);

    click(&mut h, "Map");
    click(&mut h, "Plain registers");
    assert_eq!(map_of(&h, CHIP), None);
    assert_eq!(transfers(&bench), 0, "a choice sends nothing");
}

#[test]
fn maps_of_the_project_and_of_this_pc_are_listed_and_a_file_that_is_none_is_not() {
    let bench = Bench::new();
    put(&bench, "files/regmaps/motion.toml", &map_file("motion", "My motion sensor"));
    put(&bench, "files/regmaps/both.toml", &map_file("both", "Of the project"));
    put(&bench, "files/regmaps/bad.toml", "this is no map");
    keep_on_pc(&bench, "both.toml", &map_file("both", "Of this PC"));
    keep_on_pc(&bench, "bq.toml", &map_file("bq769x2", "My own BQ76952"));
    let mut h = scanned(&bench);
    until_bus(&mut h, "the maps", |bus| bus.maps().is_ok_and(|maps| maps.len() == 3));
    let maps = h.state().bus().maps().expect("listed");
    let told: Vec<_> = maps.iter().map(|map| (map.id.as_str(), map.chip.as_str(), map.origin)).collect();
    let expected = [
        ("both", "Of the project", RegmapOrigin::Project),
        ("bq769x2", "My own BQ76952", RegmapOrigin::Pc),
        ("motion", "My motion sensor", RegmapOrigin::Project),
    ];
    assert_eq!(told, expected, "the project before this PC, this PC before the app");

    click(&mut h, "Chip 0x68");
    click(&mut h, "Map");
    click(&mut h, "Map motion");
    assert_eq!(map_of(&h, CHIP).as_deref(), Some("motion"));
    assert!(shows(&h, "may be My motion sensor"), "the map in use");
    let id = MaxLen::new("motion".to_owned()).expect("short");
    let page = block_on(bench.api.library().regmap(&bench.api.cx(), id, None)).expect("a map");
    assert_eq!((page.map.origin, page.registers.len()), (RegmapOrigin::Project, MAPS[0].registers.len()));
}
