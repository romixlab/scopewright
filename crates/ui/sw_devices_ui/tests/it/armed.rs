//! The card of a device whose levels a program arms through `ww_arming::Arming` (DEV-38): who has each level, how the
//! last arming ended and what the device declares. The device runs the generated server on a clock the tests move.

use crate::guard::connected;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_devices_ui::DevicesPanel;
use sw_hub_testkit::{ArmedDevice, ArmedKind, ArmedLevel};
use sw_panel_testkit::{shows, texts, until};
use ww_arming::End;
use ww_si::Millis;

/// The program of these tests.
const PROGRAM: &str = "ramp test";

/// The panel with a device of `kind` connected.
fn on_card(kind: ArmedKind) -> (ArmedDevice, Harness<'static, DevicesPanel>) {
    let device = ArmedDevice::start(kind);
    let api = device.api();
    let h = connected(move |hub| drop(hub.plug("armed bench", "0A11", api)));
    (device, h)
}

/// Draws frames until the window says `text`.
fn until_shown(h: &mut Harness<'_, DevicesPanel>, text: &str) {
    until(h, text, |h| shows(h, text));
}

/// The panel once `level`, by the name `named`, shows as held by [PROGRAM].
fn taken(level: ArmedLevel, named: &str) -> (ArmedDevice, Harness<'static, DevicesPanel>) {
    let (device, mut h) = on_card(ArmedKind::Telling);
    until_shown(&mut h, &format!("No program holds {named}."));
    block_on(device.arm(level, PROGRAM)).expect("the level is free");
    until_shown(&mut h, &format!("{named} is held by {PROGRAM}"));
    (device, h)
}

/// The line that says who holds `named`.
fn line(h: &Harness<'_, DevicesPanel>, named: &str) -> String {
    let about = format!("holds {named}");
    texts(h).into_iter().find(|line| line.contains(&about)).expect("a line of the level")
}

#[test]
fn a_level_without_a_program_says_so_for_each_element() {
    let (_device, mut h) = on_card(ArmedKind::Telling);
    for named in ["motor", "axis[0]", "axis[1]", "fan"] {
        until_shown(&mut h, &format!("No program holds {named}."));
    }
    assert_eq!(line(&h, "motor"), "No program holds motor.", "its start went as declared");
    h.get_by_label("can protect itself");
    assert!(h.query_by_label("Its hold times are fixed.").is_none(), "the device tells nothing of holds");
}

#[test]
fn a_level_a_program_armed_shows_its_name() {
    let (_device, h) = taken(ArmedLevel::FirstAxis, "axis[0]");
    assert_eq!(line(&h, "axis[1]"), "No program holds axis[1].", "the other axis has a program of its own");
    assert_eq!(line(&h, "motor"), "No program holds motor.");
}

#[test]
fn a_program_that_gives_no_sign_of_life_was_lost() {
    let (device, mut h) = taken(ArmedLevel::Motor, "motor");
    device.pass(Millis::new(600));
    until_shown(&mut h, "No program holds motor. It went to its safe state: ramp test was lost.");
    assert!(h.query_by_label("look at it").is_none(), "every safe value was written");
}

#[test]
fn a_program_that_is_done_ended_its_hold() {
    let (device, mut h) = taken(ArmedLevel::Motor, "motor");
    let ended = block_on(device.disarm(ArmedLevel::Motor, End::Closed)).expect("the device answers");
    assert_eq!(ended, Ok(()), "the program had the level");
    until_shown(&mut h, "No program holds motor. It went to its safe state: ramp test ended its hold.");
}

#[test]
fn a_level_that_was_left_on_kept_its_outputs() {
    let (device, mut h) = taken(ArmedLevel::Fan, "fan");
    let ended = block_on(device.disarm(ArmedLevel::Fan, End::Leave)).expect("the device answers");
    assert_eq!(ended, Ok(()), "the program had the level");
    until_shown(&mut h, "No program holds fan. It kept its outputs as they were: ramp test left it so");
}

#[test]
fn safe_values_that_were_not_written_ask_for_a_look() {
    let (device, mut h) = taken(ArmedLevel::Motor, "motor");
    device.refuse_values();
    device.pass(Millis::new(600));
    until_shown(&mut h, "ramp test was lost. 2 safe values could not be written.");
    h.get_by_label("look at it");
}

#[test]
fn a_device_that_leaves_the_state_out_does_not_tell_who_has_a_level() {
    let (device, mut h) = on_card(ArmedKind::Silent);
    for named in ["motor", "axis[]", "fan"] {
        until_shown(&mut h, &format!("The device does not tell who holds {named}."));
    }
    block_on(device.arm(ArmedLevel::Motor, PROGRAM)).expect("the level is free");
    h.run_steps(6);
    assert_eq!(line(&h, "motor"), "The device does not tell who holds motor.");
    assert!(!shows(&h, "No program holds"), "nobody knows that:\n{}", texts(&h).join("\n"));
    h.get_by_label("motor needs a program, 500 ms");
}

#[test]
fn the_card_unfolds_the_safe_values_of_a_level() {
    let (_device, mut h) = on_card(ArmedKind::Telling);
    until_shown(&mut h, "No program holds fan.");
    h.get_by_label("fan works without a program too, 2 s");
    h.get_by_label("axis[1] needs a program, 1 s");
    assert!(!shows(&h, "enabled: false"), "folded at first");
    h.get_by_label("motor needs a program, 500 ms").click();
    until_shown(&mut h, "enabled: false");
    until_shown(
        &mut h,
        "brake: true when the program is lost, false when the program is done, true before the device restarts, true when the \
         device starts",
    );
}
