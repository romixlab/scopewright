//! The Power panel on the mock dongle: it shows what the switches say and asks for what the person clicks.

use egui::accesskit::Role;
use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use portwright_api::{Ampere, GuardTrip, MeterReading, PdSource, VbusMode, VbusState, Volt};
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};
use ww_si::Millis;

fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("portwright-power", "plug", vec2(420.0, 640.0));
    until(&mut h, "the switches", |h| shows(h, "Relay: ") && shows(h, "Voltage limit: 5.5 V"));
    h
}

/// The computer gives `vbus_in`, of which the device takes `current`.
fn supply(bench: &Bench, vbus_in: Volt, current: Ampere) {
    bench.mock.with(move |state| state.reading = MeterReading { vbus_in, current });
    bench.mock.advance(Millis::new(100));
}

/// The plug is on with the plain voltage limit.
fn on() -> VbusMode {
    VbusMode::ForceOn { max_voltage: Volt::milli(5_500) }
}

fn switch_on(bench: &Bench) {
    bench.mock.with(|state| {
        state.plug_vbus = VbusState::On;
        state.plug_vbus_mode = on();
    });
    bench.mock.advance(Millis::new(100));
}

fn mode(bench: &Bench) -> VbusMode {
    bench.mock.with(|state| state.plug_vbus_mode.clone())
}

/// One arrow key to the right on the mark of the limit `name`.
fn raise(h: &mut Harness<'_, Opened>, name: &str) {
    h.get_by_role_and_label(Role::Slider, name).focus();
    h.step();
    h.key_press(Key::ArrowRight);
    h.step();
}

#[test]
fn it_shows_the_way_of_the_power() {
    let bench = Bench::start();
    switch_on(&bench);
    supply(&bench, Volt::milli(5_040), Ampere::milli(1_390));
    let mut h = open(&bench);
    until(&mut h, "the plug to be on", |h| shows(h, "Plug VBUS: on"));
    until(&mut h, "the reading", |h| shows(h, "current: 1.390 A"));
    assert!(shows(&h, "voltage: 5.04 V"));
    assert!(shows(&h, "Current limit: none"));
    h.snapshot_options("power", &snapshot_options());
}

#[test]
fn a_click_on_the_plug_switches_it() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "the plug to be off", |h| shows(h, "Plug VBUS: off"));
    h.get_by_label("Plug VBUS").click();
    until(&mut h, "the answer", |h| shows(h, "Plug VBUS is switched on"));
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the plug to be on", |h| shows(h, "Plug VBUS: on"));
    assert_eq!(mode(&bench), on());
    h.get_by_label("Plug VBUS").click();
    until(&mut h, "the answer", |h| shows(h, "Plug VBUS is switched off"));
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the plug to be off", |h| shows(h, "Plug VBUS: off"));
    assert_eq!(mode(&bench), VbusMode::ForceOff);
}

#[test]
fn a_limit_of_a_switch_that_is_on_goes_out_at_once() {
    let bench = Bench::start();
    switch_on(&bench);
    let mut h = open(&bench);
    until(&mut h, "the plug to be on", |h| shows(h, "Plug VBUS: on"));
    raise(&mut h, "Voltage limit");
    until(&mut h, "the answer", |h| shows(h, "cuts above 5.6 V"));
    assert_eq!(mode(&bench), VbusMode::ForceOn { max_voltage: Volt::milli(5_600) });
}

#[test]
fn a_limit_of_a_switch_that_is_off_waits_for_the_switch() {
    let bench = Bench::start();
    let mut h = open(&bench);
    raise(&mut h, "Voltage limit");
    until(&mut h, "the new limit", |h| shows(h, "Voltage limit: 5.6 V"));
    assert_eq!(mode(&bench), VbusMode::ForceOff);
    h.get_by_label("Plug VBUS").click();
    until(&mut h, "the answer", |h| shows(h, "Plug VBUS is switched on"));
    assert_eq!(mode(&bench), VbusMode::ForceOn { max_voltage: Volt::milli(5_600) });
}

#[test]
fn it_says_what_the_guard_cut_for() {
    let bench = Bench::start();
    let mut h = open(&bench);
    bench.mock.with(|state| {
        state.plug_vbus = VbusState::Tripped(GuardTrip::OverCurrent);
        state.plug_vbus_mode = on();
    });
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the cut", |h| shows(h, "Plug VBUS: tripped"));
    assert!(shows(&h, "Cut: over-current."));
    h.get_by_label("Plug VBUS").click();
    until(&mut h, "the answer", |h| shows(h, "Plug VBUS is switched on"));
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the plug to be on", |h| shows(h, "Plug VBUS: on"));
}

#[test]
fn a_computer_above_the_limit_is_refused() {
    let bench = Bench::start();
    supply(&bench, Volt::milli(9_100), Ampere::milli(0));
    let mut h = open(&bench);
    until(&mut h, "the reading", |h| shows(h, "voltage: 9.10 V"));
    assert!(h.get_by_label("Plug VBUS").accesskit_node().is_disabled(), "the panel knows it would be refused");
    // the header's switch is the dongle's to refuse
    h.get_by_label("VBUS out").click();
    until(&mut h, "the refusal", |h| shows(h, "VBUS is 9.10 V, over the allowed voltage"));
}

#[test]
fn the_pd_source_holds_the_plug() {
    let bench = Bench::start();
    switch_on(&bench);
    bench.mock.with(|state| {
        state.pd_source = PdSource::Source { max_current: Ampere::milli(3_000), sender_response: None };
    });
    bench.mock.advance(Millis::new(100));
    let mut h = open(&bench);
    until(&mut h, "the source to hold it", |h| h.get_by_label("Plug VBUS").accesskit_node().is_disabled());
    assert!(h.get_by_label("Cut 500 ms").accesskit_node().is_disabled());
}

#[test]
fn a_cycle_needs_the_plug_on() {
    let bench = Bench::start();
    let h = open(&bench);
    assert!(h.get_by_label("Cut 500 ms").accesskit_node().is_disabled());
}

#[test]
fn a_cycle_cuts_the_marked_lines() {
    let bench = Bench::start();
    switch_on(&bench);
    let mut h = open(&bench);
    until(&mut h, "the plug to be on", |h| shows(h, "Plug VBUS: on"));
    h.get_by_label("Cut 500 ms").click();
    until(&mut h, "the answer", |h| shows(h, "The device was off for 500 ms."));
    assert_eq!(bench.mock.with(|state| (state.vbus_cycles, state.usb_cycles)), (1, 0));
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the plug to be on again", |h| shows(h, "Plug VBUS: on"));
    h.get_by_label("D+ D−").click();
    h.step();
    h.get_by_role_and_label(Role::CheckBox, "VBUS").click();
    h.step();
    h.get_by_label("Cut 500 ms").click();
    until(&mut h, "the answer", |h| shows(h, "The device was off USB for 500 ms."));
    assert_eq!(bench.mock.with(|state| (state.vbus_cycles, state.usb_cycles)), (1, 1));
}

#[test]
fn a_running_cycle_shows_until_the_dongle_answers() {
    let bench = Bench::start();
    switch_on(&bench);
    let mut h = open(&bench);
    until(&mut h, "the plug to be on", |h| shows(h, "Plug VBUS: on"));
    bench.mock.stuck(true);
    h.get_by_label("Cut 500 ms").click();
    // the word of a running cycle goes on with its time, that of a switch at rest ends here
    until(&mut h, "the cycle to run", |h| shows(h, "Plug VBUS: off "));
    assert!(!shows(&h, "The device was off"));
}

#[test]
fn a_pulse_says_its_real_length() {
    let bench = Bench::start();
    switch_on(&bench);
    let mut h = open(&bench);
    until(&mut h, "the plug to be on", |h| shows(h, "Plug VBUS: on"));
    h.get_by_label("Pulse 1.0 ms").click();
    until(&mut h, "the answer", |h| shows(h, "VBUS was cut for 1.000 ms"));
    assert_eq!(bench.mock.with(|state| state.vbus_pulses), 1);
}

#[test]
fn the_contacts_of_the_header_switch() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "the relay to be open", |h| shows(h, "Relay: open"));
    h.get_by_label("Relay").click();
    until(&mut h, "the relay to be asked", |h| shows(h, "The relay is asked to close."));
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the relay to be closed", |h| shows(h, "Relay: closed"));
    h.get_by_label("VBUS out").click();
    until(&mut h, "the answer", |h| shows(h, "Header VBUS is switched on"));
    assert_eq!(bench.mock.with(|state| state.header_vbus), VbusState::On);
}

#[test]
fn it_keeps_the_last_values_of_a_dongle_that_left() {
    let bench = Bench::start();
    switch_on(&bench);
    let mut h = open(&bench);
    until(&mut h, "the plug to be on", |h| shows(h, "Plug VBUS: on"));
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "Plug VBUS: on"));
    assert!(h.get_by_label("Plug VBUS").accesskit_node().is_disabled());
}
