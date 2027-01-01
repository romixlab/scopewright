//! A call that restarts the supply or loses something asks each time, as in the panels of the app.

use crate::bench::{SUPPLY, Window, open_allowed, with_supply};
use egui_kittest::kittest::Queryable as _;
use sw_panel_testkit::{shows, until};

const QUESTION: &str = "Send this to psu?";

/// Presses the button `label` and waits for its question.
fn press(h: &mut Window, label: &str) {
    h.get_by_label(label).click_accesskit();
    until(h, "the question", |h| shows(h, QUESTION));
}

#[test]
fn a_restart_asks_each_time() {
    let (bench, supply) = with_supply("psu", SUPPLY);
    let mut h = open_allowed(&bench);
    for restarts in 1..=2 {
        press(&mut h, "Restart");
        assert_eq!(supply.restarts().get(), restarts - 1, "nothing is sent before the yes");
        h.get_by_label("Send it").click_accesskit();
        until(&mut h, "the restart", |_| supply.restarts().get() == restarts);
        until(&mut h, "the question to go", |h| !shows(h, QUESTION));
    }
}

#[test]
fn a_no_sends_nothing() {
    let (bench, supply) = with_supply("psu", SUPPLY);
    let mut h = open_allowed(&bench);
    press(&mut h, "Clear the log");
    h.get_by_label("Cancel").click_accesskit();
    until(&mut h, "the question to go", |h| !shows(h, QUESTION));
    assert_eq!(supply.clears().get(), 0);
}
