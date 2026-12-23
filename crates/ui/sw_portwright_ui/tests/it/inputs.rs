//! The Inputs panel on the mock dongle.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use portwright_api::{Hertz, HubLoss, HubPhase, HubState, Orientation, SwdSession, SwitchPosition};
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};
use ww_si::Millis;

fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("portwright-inputs", "inputs", vec2(480.0, 560.0));
    until(&mut h, "the action of the button", |h| shows(h, "At a press: nothing"));
    until(&mut h, "the hub", |h| shows(h, "hub: done"));
    h
}

#[test]
fn it_follows_the_button_and_the_switch() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "the button", |h| shows(h, "button: up"));
    bench.mock.with(|state| state.press_button());
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the press", |h| shows(h, "button: pressed"));
    bench.mock.with(|state| {
        state.release_button();
        state.move_switch(SwitchPosition::B);
    });
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the release", |h| shows(h, "button: up"));
    until(&mut h, "the switch", |h| shows(h, "switch: at B"));
    assert!(shows(&h, "presses: 1"));
    h.snapshot_options("inputs", &snapshot_options());
}

#[test]
fn a_picked_action_is_set_in_the_dongle() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_label("cycle").click();
    until(&mut h, "the dongle's new action", |h| shows(h, "At a press: cycle"));
    until(&mut h, "the answer", |h| shows(h, "At a press now: cycle."));
}

#[test]
fn an_action_the_dongle_did_not_take_is_not_shown_as_set() {
    let bench = Bench::start();
    bench.mock.with(|state| state.faults.button_action_lost = true);
    let mut h = open(&bench);
    h.get_by_label("cycle").click();
    until(&mut h, "the refusal", |h| shows(h, "The dongle stayed at: nothing"));
    assert!(shows(&h, "At a press: nothing"));
}

#[test]
fn an_action_without_an_answer_is_not_shown_as_set() {
    let bench = Bench::start();
    let mut h = open(&bench);
    bench.mock.stuck(true);
    h.get_by_label("data").click();
    // one frame takes the click, the next one draws what it changed
    h.step();
    h.step();
    assert!(shows(&h, "At a press: nothing"));
}

#[test]
fn a_refused_press_shows_the_dongles_reason() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_label("VBUS").click();
    until(&mut h, "the dongle's new action", |h| shows(h, "At a press: VBUS"));
    // the plug is off, and no press switched it off: a press must not switch it on
    bench.mock.with(|state| state.press_button());
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the reason", |h| shows(h, "The last press was refused: The switch is off"));
}

#[test]
fn reset_the_hub_asks_the_dongle() {
    let bench = Bench::start();
    let mut h = open(&bench);
    assert!(shows(&h, "hub losses: never lost"));
    h.get_by_label("Reset the hub").click();
    until(&mut h, "the question", |h| shows(h, "Send it"));
    assert_eq!(bench.mock.with(|state| state.hub.recoveries), 0, "nothing is sent before the yes");
    h.get_by_label("Send it").click();
    until(&mut h, "the answer", |h| shows(h, "The hub resets now"));
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the reset", |h| shows(h, "hub losses: came back once"));
    assert_eq!(bench.mock.with(|state| state.hub.recoveries), 1);
}

#[test]
fn a_hub_that_was_lost_says_why() {
    let bench = Bench::start();
    let mut h = open(&bench);
    bench.mock.with(|state| {
        state.hub = HubState {
            phase: HubPhase::Configuring,
            recoveries: 3,
            last_cause: Some(HubLoss::I2cProbe),
        };
    });
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the phase", |h| shows(h, "hub: configuring, 1 of 3 done"));
    assert!(shows(&h, "hub losses: came back 3 times"));
    assert!(shows(&h, "The last time, the hub was silent on I2C."));
}

#[test]
fn a_debugger_shows_with_its_clock_and_lines() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "no debugger", |h| shows(h, "debugger: none"));
    bench.mock.with(|state| {
        let clock = Hertz::base(2_000_000_u32);
        state.swd_session = SwdSession::Connected { clock, orientation: Orientation::Swapped };
    });
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the debugger", |h| shows(h, "debugger: connected"));
    assert!(shows(&h, "clock: 2.0 MHz"));
    assert!(shows(&h, "lines: SWDIO on SBU1"));
}

#[test]
fn it_keeps_the_last_values_of_a_dongle_that_left() {
    let bench = Bench::start();
    bench.mock.with(|state| state.move_switch(SwitchPosition::B));
    let mut h = open(&bench);
    until(&mut h, "the switch", |h| shows(h, "switch: at B"));
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "switch: at B"));
    bench.plug();
    until(&mut h, "the dongle to be back", |h| !shows(h, "Not connected."));
}
