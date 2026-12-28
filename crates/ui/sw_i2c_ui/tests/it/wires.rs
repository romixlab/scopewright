//! The wires of the tile and the rows under them: a bus is turned on and scanned from an empty tile, and each cause
//! that keeps one from being used shows its reason and the step that helps (I2C-4).
//!
//! The fake bus gives the order of the steps, the lines that are held low and a device without pins of its own.
//! Portwright's mock gives who has the pins, the level and the measurement.

use crate::{BUS, Bench, ROLE, at};
use egui::{Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use portwright_api::SbuFunction;
use sw_api::Caller;
use sw_commands::Commands;
use sw_device_panels::PanelApi;
use sw_fake_device::{FakeI2c, I2cLine, I2cStep};
use sw_i2c::control::SPEED_MAX;
use sw_i2c_ui::{BusState, BusTile};
use sw_panel_testkit::{Bench as Mock, shows, until};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ww_si::Hz;

/// A tile with room for the wires.
const WIDE: Vec2 = vec2(900.0, 700.0);
/// A tile in which the wires are a list.
const NARROW: Vec2 = vec2(500.0, 900.0);
/// The bus on the header.
const HEADER: &str = "i2c[1]";

type Tile = Harness<'static, BusTile>;

/// The tile of `bus`, drawn until the device was read.
fn open(commands: &Commands, api: Caller, bus: &str, size: Vec2) -> Tile {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let pins = PanelApi::on(commands, runtime.clone());
    let tile = BusTile::new(api.promises(runtime), pins, ROLE, bus).expect("a bus");
    let mut h = sw_ui_testkit::settled(size, manual, BusTile::ui, tile);
    until(&mut h, "the bus", |h| state(h) != BusState::Reading);
    h
}

/// The tile of a fake bus that is off, with a level of 3.3 V.
fn on_fake(bench: &Bench, size: Vec2) -> Tile {
    fake(bench).start_off();
    fake(bench).set_level(3_300);
    open(&bench.commands, bench.api.clone(), BUS, size)
}

fn fake(bench: &Bench) -> &FakeI2c {
    &bench.device.i2cs()[0]
}

/// A session with the mock dongle, its project in a scratch folder.
fn dongle() -> (Mock, tempfile::TempDir) {
    let mock = Mock::start();
    let root = tempfile::tempdir().expect("a scratch folder");
    mock.commands.use_folders(sw_paths::Folders::under(root.path().to_owned()));
    (mock, root)
}

/// The tile of `bus` of the mock dongle, once its pins were read.
fn on_mock(mock: &Mock, bus: &str) -> Tile {
    let mut h = open(&mock.commands, mock.commands.caller(), bus, WIDE);
    until(&mut h, "the pins", |h| shows(h, "VIO off") || shows(h, "VIO 3.30 V"));
    h
}

fn state(h: &Harness<'_, BusTile>) -> BusState {
    h.state().bus().state()
}

fn is_off(h: &Harness<'_, BusTile>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Clicks `label` once it can be clicked.
fn click(h: &mut Tile, label: &str) {
    until(h, label, |h| h.query_by_label(label).is_some_and(|node| !node.accesskit_node().is_disabled()));
    h.get_by_label(label).click();
    h.step();
}

/// Hovers `label` until its tooltip says `text`.
fn says(h: &mut Tile, label: &str, text: &str) {
    h.get_by_label(label).hover();
    until(h, text, |h| shows(h, text));
}

/// Turns the fake bus on and waits for the end of the scan.
fn turn_on(h: &mut Tile) {
    click(h, "Turn on and scan");
    until(h, "the chips", |h| h.query_by_label("On the wires: 0x68").is_some());
}

#[test]
fn turn_on_and_scan_asks_step_by_step() {
    let bench = Bench::new();
    let mut h = on_fake(&bench, WIDE);
    assert_eq!(fake(&bench).steps(), [], "nothing is sent before a click");
    assert!(shows(&h, "SCL not known") && !shows(&h, "SCL low"), "a bus that is off tells no levels");

    turn_on(&mut h);
    assert_eq!(fake(&bench).steps(), [I2cStep::Pullups(false), I2cStep::On, I2cStep::Scan]);
    assert!(shows(&h, "on, 100 kHz"));
    assert!(shows(&h, "SCL high") && shows(&h, "SDA high"));
    assert!(!shows(&h, "Turn on and scan"), "it is on");

    click(&mut h, "Turn off");
    until(&mut h, "the bus off", |h| state(h) == BusState::Off { takes_from: None });
    assert_eq!(fake(&bench).steps().last(), Some(&I2cStep::Off));
}

#[test]
fn the_first_refusal_ends_the_steps_and_is_named() {
    let bench = Bench::new();
    let mut h = on_fake(&bench, WIDE);
    fake(&bench).hold(true);
    click(&mut h, "Turn on and scan");
    until(&mut h, "the refusal", |h| shows(h, "Stopped at "));
    assert!(!fake(&bench).steps().contains(&I2cStep::Scan), "nothing after the refusal");
    assert!(!fake(&bench).is_on());
}

#[test]
fn a_click_on_a_chip_picks_it() {
    let bench = Bench::new();
    let mut h = on_fake(&bench, WIDE);
    turn_on(&mut h);
    assert_eq!(h.state().bus().picked(), None, "nothing is picked by itself");
    until(&mut h, "what the chip at 0x08 may be", |h| {
        h.state().bus().found().is_some_and(|found| found.len() == 2)
    });
    click(&mut h, "On the wires: 0x08");
    until(&mut h, "the pick", |h| h.state().bus().picked() == Some(at(0x08)));
}

#[test]
fn a_narrow_tile_lists_the_chips() {
    let bench = Bench::new();
    let mut h = on_fake(&bench, NARROW);
    assert!(shows(&h, "Levels not known"));
    turn_on(&mut h);
    assert!(shows(&h, "SCL high, SDA high"));
    click(&mut h, "On the wires: 0x68");
    until(&mut h, "the pick", |h| h.state().bus().picked() == Some(at(0x68)));
}

#[test]
fn what_is_set_goes_into_the_file_and_to_a_bus_that_is_on() {
    let bench = Bench::new();
    let mut h = on_fake(&bench, WIDE);
    click(&mut h, "400 kHz");
    click(&mut h, "At most");
    click(&mut h, "In the dongle");
    let file = h.state().bus().file().expect("a file").clone();
    assert_eq!((file.speed, file.pullups), (Some(SPEED_MAX), true));
    assert!(file.stretch_timeout.is_some());
    until(&mut h, "the file kept", |h| !h.state().bus().is_file_unkept());
    assert_eq!(fake(&bench).steps(), [], "a bus that is off is asked nothing");

    turn_on(&mut h);
    assert_eq!(fake(&bench).steps().first(), Some(&I2cStep::Pullups(true)));
    assert!(shows(&h, "on, 400 kHz"));

    let before = fake(&bench).steps().len();
    click(&mut h, "100 kHz");
    until(&mut h, "the new speed", |h| shows(h, "on, 100 kHz"));
    assert_eq!(fake(&bench).steps()[before..], [I2cStep::On], "set up again, not scanned");
    assert_eq!(h.state().bus().file().and_then(|file| file.speed), Some(Hz::new(100_000)));
}

#[test]
fn a_data_line_held_low_is_named_and_freed() {
    let bench = Bench::new();
    let mut h = on_fake(&bench, WIDE);
    turn_on(&mut h);
    assert!(!shows(&h, "Free the bus"), "the settings of a bus that is on are folded");
    click(&mut h, "Pull-ups on my board, stretch the device's own");
    h.run_steps(4);
    assert!(is_off(&h, "Free the bus"), "no line is held");
    fake(&bench).stick(I2cLine::Sda, true);
    click(&mut h, "Scan");
    until(&mut h, "the reason", |h| shows(h, "SDA is held low. \"Free the bus\" helps"));
    assert!(shows(&h, "SDA low") && shows(&h, "SCL high"));
    until(&mut h, "the step that stopped", |h| shows(h, "Stopped at scanning: SDA is held low."));

    click(&mut h, "Free the bus");
    until(&mut h, "a free bus", |h| state(h).is_on());
    assert_eq!(fake(&bench).steps().last(), Some(&I2cStep::Free));
}

#[test]
fn a_clock_held_low_stays_named_when_pulses_do_not_help() {
    let bench = Bench::new();
    let mut h = on_fake(&bench, WIDE);
    turn_on(&mut h);
    fake(&bench).stick(I2cLine::Scl, false);
    click(&mut h, "Scan");
    until(&mut h, "the reason", |h| shows(h, "SCL is held low. \"Free the bus\" helps"));
    click(&mut h, "Free the bus");
    until(&mut h, "the pulses", |_| fake(&bench).steps().last() == Some(&I2cStep::Free));
    until(&mut h, "the button again", |h| !is_off(h, "Free the bus"));
    assert!(shows(&h, "SCL is held low"));
}

#[test]
fn a_level_is_chosen_before_the_bus_is_turned_on() {
    let (mock, _root) = dongle();
    let mut h = on_mock(&mock, BUS);
    until(&mut h, "the reason", |h| shows(h, "The lines have no level: VIO is off."));
    assert!(is_off(&h, "Turn on and scan"));
    says(&mut h, "Turn on and scan", "Choose the level of the lines first");
    assert_eq!(mock.mock.with(|state| state.vio_mv), 0, "nothing is preset");

    click(&mut h, "In the dongle");
    click(&mut h, "1.8 V");
    click(&mut h, "Turn on and scan");
    until(&mut h, "the end of the scan", |h| h.state().bus().found().is_some());
    until(&mut h, "the bus on", |h| state(h).is_on() && shows(h, "on, 100 kHz"));
    let (level, pullups) = mock.mock.with(|state| (state.vio_mv, state.sbu_pull_ups()));
    assert_eq!((level, pullups), (1_800, true));
    until(&mut h, "the level at the wires", |h| shows(h, "VIO 1.80 V"));
}

#[test]
fn a_level_still_on_its_way_is_waited_for() {
    let (mock, _root) = dongle();
    let mut h = on_mock(&mock, BUS);
    click(&mut h, "In the dongle");
    click(&mut h, "3.3 V");
    mock.mock.with(|state| state.vio_busy_reads = 3);
    click(&mut h, "Turn on and scan");
    until(&mut h, "the end of the scan", |h| h.state().bus().found().is_some());
    assert_eq!(mock.mock.with(|state| state.vio_busy_reads), 0, "it was read until it was there");
    assert!(!shows(&h, "Stopped at"));
}

#[test]
fn who_holds_the_pins_is_named_and_let_go() {
    let (mock, _root) = dongle();
    mock.mock.with(|state| {
        state.vio_mv = 3_300;
        state.sbu_function = SbuFunction::Swd;
    });
    let mut h = on_mock(&mock, BUS);
    until(&mut h, "the holder", |h| shows(h, "In use by an SWD session. \"Let go and turn on\" ends that"));
    assert!(is_off(&h, "Measure"));
    click(&mut h, "In the dongle");
    click(&mut h, "Let go and turn on");
    until(&mut h, "the bus on", |h| state(h).is_on());
    assert_eq!(mock.mock.with(|state| state.sbu_function), SbuFunction::I2c);
}

#[test]
fn pull_ups_above_the_measured_level_are_refused() {
    let (mock, _root) = dongle();
    mock.mock.with(|state| state.target.lines_mv = Some([1_800, 1_800]));
    let mut h = on_mock(&mock, BUS);
    click(&mut h, "Measure");
    until(&mut h, "the measurement", |h| shows(h, "The target is at 1.80 V.") && shows(h, "VIO 1.80 V"));
    assert!(!is_off(&h, "In the dongle"), "at the board's own level");
    click(&mut h, "3.3 V");
    until(&mut h, "the refusal", |h| is_off(h, "In the dongle"));
    says(&mut h, "In the dongle", "Your board holds the lines at 1.80 V and VIO is 3.30 V");
    assert!(!is_off(&h, "Turn on and scan"), "the board's own pull-ups are no danger");
}

#[test]
fn the_header_says_whose_pins_it_takes() {
    let (mock, _root) = dongle();
    mock.mock.with(|state| state.vio_mv = 3_300);
    let mut h = on_mock(&mock, HEADER);
    until(&mut h, "whose pins", |h| shows(h, "Takes H1 and H2. In use by"));
    assert!(is_off(&h, "In the dongle") && is_off(&h, "Measure"), "the header has neither");
    click(&mut h, "Turn on and scan");
    until(&mut h, "the bus on", |h| state(h).is_on() && h.state().bus().found().is_some());
    assert!(!shows(&h, "Stopped at"), "no pull-ups are asked for");
}

#[test]
fn a_device_that_left_keeps_what_was_read() {
    let (mock, _root) = dongle();
    mock.mock.with(|state| state.vio_mv = 3_300);
    let mut h = on_mock(&mock, BUS);
    mock.unplug();
    until(&mut h, "the reason", |h| shows(h, "The bus comes back with the device."));
    for control in [
        "Turn on and scan",
        "Scan",
        "Free the bus",
        "Turn off",
        "Measure",
        "3.3 V",
        "100 kHz",
    ] {
        assert!(is_off(&h, control), "{control}");
    }
    mock.plug();
    until(&mut h, "the device back", |h| !matches!(state(h), BusState::Away { .. }));
}
