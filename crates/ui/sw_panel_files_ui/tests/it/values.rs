//! Values set from the panel reach the device, those past a limit do not.

use crate::bench::{PATH, SUPPLY, allow, enter, is_off, open, open_allowed, put, with_supply};
use egui_kittest::kittest::Queryable as _;
use sw_panel_testkit::{shows, until};
use ww_si::Fixed;

#[test]
fn a_typed_value_reaches_the_supply() {
    let (bench, supply) = with_supply("psu", SUPPLY);
    let mut h = open_allowed(&bench);
    enter(&mut h, "Set voltage", "3.3");
    until(&mut h, "the supply's answer", |h| shows(h, "Set voltage: 3.300"));
    assert_eq!(supply.voltage(), Fixed::new(3_300));
    until(&mut h, "what was done", |h| shows(h, "output.voltage is set to 3.300 V."));
}

#[test]
fn a_switch_reaches_the_supply() {
    let (bench, supply) = with_supply("psu", SUPPLY);
    let mut h = open_allowed(&bench);
    h.get_by_label("Output on").click_accesskit();
    until(&mut h, "the output", |_| supply.is_enabled());
    until(&mut h, "the switch", |h| shows(h, "Output on: on"));
}

#[test]
fn a_value_past_the_limit_of_the_panel_is_not_sent() {
    let (bench, supply) = with_supply("psu", SUPPLY);
    let mut h = open_allowed(&bench);
    enter(&mut h, "Set voltage", "30");
    until(&mut h, "the reason", |h| shows(h, "The panel allows no more than 24 V"));
    assert_eq!(supply.voltage(), Fixed::new(5_000));
}

#[test]
fn a_part_that_does_not_fit_the_supply_is_off_with_the_reason() {
    let (bench, _supply) = with_supply("psu", &SUPPLY.replace("max=(V)24 step=(mV)10", "max=(A)24"));
    let mut h = open(&bench);
    until(&mut h, "the values", |h| shows(h, "Voltage: 0.000 V"));
    allow(&mut h);
    until(&mut h, "the switch", |h| !is_off(h, "Output on"));
    assert!(is_off(&h, "Set voltage"), "a limit in A fits no voltage");
    put(&bench, PATH, &SUPPLY.replace("psu.output.enabled\" label", "psu.output.engaged\" label"));
    until(&mut h, "the reason", |h| shows(h, "Output on: The device has no output.engaged"));
}

#[test]
fn a_condition_of_the_panel_keeps_its_part_off() {
    let (bench, supply) = with_supply("psu", SUPPLY);
    let mut h = open_allowed(&bench);
    until(&mut h, "the button", |h| !is_off(h, "Clear the log"));
    h.get_by_label("Output on").click_accesskit();
    until(&mut h, "the button to be off", |h| is_off(h, "Clear the log"));
    assert_eq!(supply.clears().get(), 0);
}

#[test]
fn a_slider_sets_what_it_is_dragged_to() {
    let text = SUPPLY.replace("field set-v", "slider set-v").replace("max=(V)24", "min=(V)0 max=(V)10");
    let (bench, supply) = with_supply("psu", &text);
    let mut h = open(&bench);
    until(&mut h, "the values", |h| shows(h, "5.000 V"));
    allow(&mut h);
    h.get_by_label("Set voltage").focus();
    h.run_steps(2);
    h.key_press(egui::Key::ArrowRight);
    until(&mut h, "another voltage", |_| supply.voltage() > Fixed::new(5_000));
    assert_eq!(supply.voltage().get() % 10, 0, "on a step of 10 mV");
}
