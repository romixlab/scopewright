//! What needs a yes is asked for before it is sent, in every panel (DEV-34): Cancel is the default, nothing is sent
//! before the yes, and a question goes with its device and with its panel. A setting is only kept, so it runs at once.

use egui::accesskit::Role;
use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use portwright_api::ButtonAction;
use std::cell::Cell;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_panel_testkit::{Bench, Opened, shows, until};
use ww_si::Millis;

const QUESTION: &str = "Send this to portwright0?";

/// The meter of a dongle that has counted 1 mAh.
fn open(bench: &Bench) -> Harness<'static, Opened> {
    bench.mock.with(|state| state.totals.charge = ww_si::Coulomb::base(3.6));
    let mut h = bench.open("portwright-meter", "meter", vec2(420.0, 700.0));
    until(&mut h, "the charge", |h| shows(h, "charge: 1.00 mAh"));
    h
}

/// The settings of a dongle, read.
fn settings(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("portwright-settings", "device.settings", vec2(420.0, 800.0));
    until(&mut h, "the settings", |h| shows(h, "Plug VBUS at power-on: off"));
    h
}

/// Presses Reset, which loses the totals, and waits for its question. Not by the pointer: values that still come in
/// can move the button away from under a click.
fn reset(h: &mut Harness<'_, Opened>) {
    h.get_by_label("Reset").click_accesskit();
    until(h, "the question", |h| shows(h, QUESTION));
}

/// Scrolls to Reset and waits until it stands still.
fn scroll_to_reset(h: &mut Harness<'_, Opened>) {
    h.get_by_label("Reset").scroll_to_me();
    h.run_steps(2);
    let last = Cell::new(None);
    until(h, "Reset to stand still", |h| {
        let rect = h.get_by_label("Reset").rect();
        last.replace(Some(rect)) == Some(rect)
    });
}

/// How many questions wait for the person.
fn waiting(bench: &Bench) -> usize {
    let filter = ApprovalFilter { actor: None, pending: true };
    bench.commands.actors().approvals(filter, bench.commands.now()).len()
}

/// The charge the dongle itself has counted, in ampere seconds.
fn charge(bench: &Bench) -> f64 {
    bench.mock.with(|state| state.totals.charge.to_f64())
}

#[test]
fn a_panel_just_opened_asks_nothing() {
    let bench = Bench::start();
    let mut h = bench.open("portwright-meter", "meter", vec2(420.0, 500.0));
    until(&mut h, "the meter to be read", |h| shows(h, "current: "));
    assert!(!shows(&h, "Cancel"), "no question without a request");
}

#[test]
fn a_harmless_request_runs_at_once() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_role_and_label(Role::Slider, "Averaging window").click();
    until(&mut h, "the answer", |h| {
        assert!(!shows(h, QUESTION), "a new window loses nothing");
        shows(h, "One value is averaged over")
    });
}

#[test]
fn a_setting_is_kept_without_a_question() {
    let bench = Bench::start();
    let mut h = settings(&bench);
    h.get_by_label("data").click();
    until(&mut h, "the action", |h| {
        assert!(!shows(h, QUESTION), "a setting can be moved back");
        shows(h, "A press of the button: data")
    });
    assert_eq!(bench.mock.with(|state| state.settings.button_action), ButtonAction::ToggleData);
}

#[test]
fn defaults_asks_as_it_loses_every_setting() {
    let bench = Bench::start();
    bench.mock.with(|state| state.settings.button_action = ButtonAction::ToggleData);
    let mut h = settings(&bench);
    h.get_by_label("Defaults").click();
    until(&mut h, "the question", |h| shows(h, QUESTION));
    assert!(shows(&h, "Data on the device is lost."));
    assert_eq!(
        bench.mock.with(|state| state.settings.button_action),
        ButtonAction::ToggleData,
        "nothing is sent yet"
    );
    h.get_by_label("Send it").click();
    until(&mut h, "the first action", |h| shows(h, "A press of the button: nothing"));
}

#[test]
fn a_dangerous_request_waits_for_the_yes() {
    let bench = Bench::start();
    let mut h = open(&bench);
    reset(&mut h);
    assert!(shows(&h, "meter.reset_totals"), "the question names the call");
    assert!(shows(&h, "Data on the device is lost."));
    assert!(charge(&bench) > 3.0, "nothing is sent before the yes");
    assert!(!shows(&h, "The totals start at zero."));

    h.get_by_label("Send it").click();
    until(&mut h, "the answer", |h| shows(h, "The totals start at zero."));
    assert!(!shows(&h, QUESTION), "the question went");
    bench.mock.advance(Millis::new(100));
    until(&mut h, "no charge", |h| shows(h, "charge: 0.00 mAh"));

    reset(&mut h);
    assert_eq!(waiting(&bench), 1, "the next reset asks again");
}

#[test]
fn a_question_scrolls_into_view_once() {
    const TALL: f32 = 260.0;
    let is_in_view = |h: &Harness<'_, Opened>, label: &str| {
        let rect = h.get_by_label(label).rect();
        rect.top() >= 0.0 && rect.bottom() <= TALL
    };
    let bench = Bench::start();
    let mut h = bench.open("portwright-meter", "meter", vec2(420.0, TALL));
    // Reset is off until the totals are read; an empty field shows its name too
    until(&mut h, "the charge", |h| shows(h, "charge: 0.00 mAh"));
    reset(&mut h);
    until(&mut h, "Send it in view", |h| is_in_view(h, "Send it"));
    assert!(!is_in_view(&h, "Reset"), "the window is short");

    scroll_to_reset(&mut h);
    assert!(is_in_view(&h, "Reset"), "an open question leaves the person's scrolling alone");
}

#[test]
fn a_no_sends_nothing() {
    let bench = Bench::start();
    let mut h = open(&bench);
    reset(&mut h);
    h.get_by_label("Cancel").click();
    until(&mut h, "the no", |h| shows(h, "Not sent: cancelled in the panel."));
    assert!(!shows(&h, QUESTION), "the question went");
    assert_eq!(waiting(&bench), 0);
    assert!(charge(&bench) > 3.0, "the dongle still has its totals");
}

#[test]
fn enter_and_escape_say_no() {
    for key in [Key::Enter, Key::Escape] {
        let bench = Bench::start();
        let mut h = open(&bench);
        reset(&mut h);
        h.key_press(key);
        until(&mut h, "the no", |h| shows(h, "Not sent: cancelled in the panel."));
        assert!(charge(&bench) > 3.0, "{key:?} sends nothing");
    }
}

#[test]
fn a_question_goes_with_its_device() {
    let bench = Bench::start();
    let mut h = open(&bench);
    reset(&mut h);
    bench.unplug();
    until(&mut h, "the no", |h| shows(h, "Not sent: the device left before the answer."));
    assert!(!shows(&h, QUESTION));
    assert_eq!(waiting(&bench), 0);
}

#[test]
fn a_question_goes_with_its_panel() {
    let bench = Bench::start();
    let mut h = open(&bench);
    reset(&mut h);
    assert_eq!(waiting(&bench), 1);
    drop(h);
    assert_eq!(waiting(&bench), 0);
    assert!(charge(&bench) > 3.0);
}
