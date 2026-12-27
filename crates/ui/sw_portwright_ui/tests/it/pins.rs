//! The Pins panel on the mock dongle: who holds the pins, and what each control asks for.

use egui::{pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use portwright_api::{BoardVariant, CcPull, Orientation, SbuFunction, VbusMode, VbusState, Volt};
use sw_mock_portwright::MockPortwright;
use sw_mock_portwright::mock::Supply;
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};
use ww_si::Millis;

fn open(bench: &Bench) -> Harness<'static, Opened> {
    wide(bench, 420.0)
}

/// The panel in a tile `width` points wide.
fn wide(bench: &Bench, width: f32) -> Harness<'static, Opened> {
    let mut h = bench.open("portwright-pins", "sbu", vec2(width, 960.0));
    until(&mut h, "the dongle to be read", |h| {
        shows(h, "portwright0: live") && shows(h, "Data lines: connected")
    });
    h
}

/// A dongle whose SBU pins `function` holds, on this side of the plug.
fn held_by(function: SbuFunction, orientation: Orientation) -> Bench {
    let bench = Bench::start();
    bench.mock.with(move |state| {
        state.vio_mv = 3_300;
        state.sbu_function = function;
        state.orientation = orientation;
    });
    bench
}

fn is_off(h: &Harness<'_, Opened>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn it_shows_who_holds_the_pins() {
    let bench = held_by(SbuFunction::Swd, Orientation::Normal);
    let mut h = open(&bench);
    until(&mut h, "the wires", |h| shows(h, "SBU1: SWCLK") && shows(h, "SBU2: SWDIO"));
    until(&mut h, "the level", |h| shows(h, "VIO level: 3.300"));
    assert!(is_off(&h, "UART"), "the pins are taken");
    assert!(is_off(&h, "USB"), "the pins are taken");
    h.snapshot_options("pins", &snapshot_options());
}

#[test]
fn a_swapped_plug_exchanges_the_wires() {
    let bench = held_by(SbuFunction::I2c, Orientation::Normal);
    let mut h = open(&bench);
    until(&mut h, "the wires", |h| shows(h, "SBU1: SCL"));
    h.get_by_label("swapped").click();
    until(&mut h, "the wires exchanged", |h| shows(h, "SBU1: SDA") && shows(h, "SBU2: SCL"));
}

#[test]
fn let_go_frees_the_pins() {
    let bench = held_by(SbuFunction::Swd, Orientation::Normal);
    let mut h = open(&bench);
    until(&mut h, "the wires", |h| shows(h, "SBU1: SWCLK"));
    h.get_by_label("Let go").click();
    until(&mut h, "the answer", |h| shows(h, "The SBU pins are free."));
    until(&mut h, "free pins", |h| !shows(h, "SBU1: SWCLK") && is_off(h, "Let go"));
    assert_eq!(bench.mock.with(|state| state.sbu_function), SbuFunction::Off);
}

#[test]
fn the_usb_tile_routes_free_pins_to_the_hub() {
    let bench = Bench::start();
    bench.mock.with(|state| state.variant = BoardVariant::Plus);
    let mut h = open(&bench);
    until(&mut h, "free pins", |h| !is_off(h, "USB"));
    h.get_by_label("USB").click();
    until(&mut h, "the route", |h| shows(h, "SBU1: USB"));
    assert_eq!(bench.mock.with(|state| state.sbu_function), SbuFunction::Usb);
}

#[test]
fn a_main_board_offers_no_usb_on_the_sbu_pins() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "the board", |h| shows(h, "SBU as USB"));
    let usb = h.get_by_label("USB").accesskit_node();
    assert!(usb.is_disabled());
    assert_eq!(
        usb.description().as_deref(),
        Some("Only the Plus board has a port of its hub wired to the SBU pins.")
    );
}

#[test]
fn nothing_reaches_past_the_right_edge() {
    let bench = held_by(SbuFunction::Swd, Orientation::Normal);
    let mut h = open(&bench);
    until(&mut h, "the level", |h| shows(h, "VIO level: 3.300"));
    let right = |label: &str| h.get_by_label(label).rect().right();
    let (above, below) = (right("Let go"), right("Give back"));
    assert!((above - below).abs() < 0.5, "\"Let go\" ends at {above}, \"Give back\" under the level at {below}");
}

#[test]
fn pullups_without_vio_say_why_not() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "the pull-ups", |h| shows(h, "Pull-ups: no pull"));
    h.get_by_label("Pull-ups").click();
    until(&mut h, "the reason", |h| shows(h, "No power on VIO"));
    assert!(!bench.mock.with(|state| state.sbu_pull_ups()));
}

#[test]
fn a_usual_level_is_set() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "VIO off", |h| shows(h, "VIO level: 0.000"));
    h.get_by_label("1.8").click();
    until(&mut h, "the level", |h| shows(h, "VIO level: 1.800"));
}

#[test]
fn the_bar_starts_at_off() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "VIO off", |h| shows(h, "VIO level: 0.000"));
    let bar = h.get_by_label("VIO").rect();
    let place = pos2(bar.left() + bar.width() * (1.8 / 3.3), bar.center().y);
    h.drag_at(place);
    h.drop_at(place);
    until(&mut h, "the level under the pointer", |h| shows(h, "VIO level: 1.800"));
}

#[test]
fn the_wires_stand_on_one_line() {
    let bench = held_by(SbuFunction::Swd, Orientation::Normal);
    let mut h = open(&bench);
    until(&mut h, "the wires", |h| shows(h, "SBU1: SWCLK"));
    let middle = |label: &str| h.get_by_label(label).rect().center().y;
    let line = middle("SBU1");
    for label in ["SBU2", "SBU level", "Pull-ups"] {
        assert!((middle(label) - line).abs() < 1.0, "{label} is on another line");
    }
}

#[test]
fn the_level_of_the_target_is_found_and_taken() {
    let bench = Bench::start();
    bench.mock.with(|state| state.target.lines_mv = Some([1_800, 0]));
    let mut h = open(&bench);
    until(&mut h, "free pins", |h| !is_off(h, "Find the level"));
    h.get_by_label("Find the level").click();
    until(&mut h, "the target's level", |h| shows(h, "The target is at 1.80 V."));
    until(&mut h, "VIO at it", |h| shows(h, "VIO level: 1.800"));
}

#[test]
fn a_board_with_a_fixed_level_offers_no_other() {
    let bench = Bench::start();
    bench.mock.with(|state| {
        state.vio_supply = Supply::Fixed;
        state.vio_mv = 3_300;
    });
    let mut h = open(&bench);
    until(&mut h, "the fixed level", |h| shows(h, "VIO level: 3.300"));
    until(&mut h, "the bar to be off", |h| is_off(h, "VIO"));
    assert!(is_off(&h, "Find the level"));
}

#[test]
fn the_usb_data_is_cut() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_label("Data lines").click();
    until(&mut h, "the cut", |h| shows(h, "Data lines: cut"));
}

#[test]
fn the_header_uart_has_nothing_to_give_back() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "the holder", |h| shows(h, "H1 and H2: In use by"));
    assert!(is_off(&h, "Give back"));
}

#[test]
fn it_keeps_the_last_values_of_a_dongle_that_left() {
    let bench = held_by(SbuFunction::Swd, Orientation::Normal);
    let mut h = open(&bench);
    until(&mut h, "the wires", |h| shows(h, "SBU1: SWCLK"));
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "SBU1: SWCLK"));
    bench.plug();
    until(&mut h, "the dongle to be back", |h| !shows(h, "Not connected."));
}

#[test]
fn the_board_grows_with_the_tile() {
    let bench = Bench::start();
    let board = |width: f32| {
        let h = wide(&bench, width);
        h.get_by_label("Portwright").rect()
    };
    let (narrow, broad) = (board(420.0), board(700.0));
    assert!(broad.width() > 1.5 * narrow.width(), "{narrow:?} and {broad:?}");
    assert!(broad.right() <= 700.0, "nothing goes past the tile");
}

/// What is on the CC line is known once the dongle pulls it itself, and says nothing of the side of the plug.
#[test]
fn the_cc_line_tells_what_is_plugged_in_and_not_its_side() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "no pull of its own", |h| shows(h, "CC: not known"));
    for (pull, said) in [
        (CcPull::Rd, "CC: device (Rd)"),
        (CcPull::Ra, "CC: cable chip (Ra)"),
        (CcPull::Open, "CC: nothing"),
    ] {
        bench.mock.with(move |state| {
            state.plug_vbus_mode = VbusMode::ForceOn { max_voltage: Volt::milli(5_500) };
            state.plug_vbus = VbusState::On;
            state.plug_pull = pull;
        });
        bench.mock.advance(Millis::new(100));
        until(&mut h, said, |h| shows(h, said));
        assert!(!shows(&h, "CC1") && !shows(&h, "turned"), "{:?}", sw_panel_testkit::texts(&h));
    }
}

/// Older firmware declares what is on the CC line and does not serve it: the panel is live, and that value stays open.
#[test]
fn a_cc_line_the_firmware_does_not_serve_has_no_value() {
    let bench = Bench::on(MockPortwright::start_unserved("plug.cc"));
    let mut h = open(&bench);
    until(&mut h, "the CC line without a value", |h| shows(h, "CC: –"));
}
