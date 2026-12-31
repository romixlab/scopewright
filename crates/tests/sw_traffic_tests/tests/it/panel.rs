//! The Live traffic view as a person uses it.

use crate::made::{App, LOST, Module};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_os_traffic::Way;
use sw_panel_testkit::{Opened, shows, until};
use sw_traffic_ui::TRAFFIC;

fn view(app: &App) -> Harness<'static, Opened> {
    let kind = sw_panels::widget_kind(TRAFFIC).expect("the kind is linked");
    let mut h = app.bench.show((kind.spawn)(None), vec2(520.0, 640.0));
    until(&mut h, "the cards", |h| shows(h, "eth0"));
    h
}

/// Whether the button or the box `label` can be used.
fn is_on(h: &Harness<'_, Opened>, label: &str) -> bool {
    !h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn the_view_says_what_is_captured_before_and_while_it_runs() {
    let app = App::new();
    let mut h = view(&app);
    assert!(!is_on(&h, "Record"), "nothing is ticked");
    assert!(!is_on(&h, "odd0"), "nothing reads it");
    h.get_by_label("eth0").click();
    until(&mut h, "what is captured", |h| shows(h, "What all programs of this PC send and receive over eth0."));
    assert!(shows(&h, "They go onto the tape of this project"));
    assert!(shows(&h, "The module says: \"Reads the packets"), "its reason is told as its own");
    h.get_by_label("Packets for other PCs too").click();
    until(&mut h, "the wider capture", |h| shows(h, "and what other PCs send that reaches it"));
    assert!(app.pc.asked().is_empty(), "nothing is captured before Record");

    h.get_by_label("Record").click();
    until(&mut h, "the capture", |h| shows(h, "Captured now: What all programs"));
    until(&mut h, "the loss", |h| shows(h, &format!("{LOST} packets were lost")));
    assert!(shows(&h, "They go onto the tape of this project"));
    h.get_by_label("Stop").click();
    until(&mut h, "the end", |h| shows(h, "Record captures"));
    assert!(!shows(&h, "The last capture ended"), "a stop is no failure");
}

#[test]
fn without_the_right_the_cards_are_listed_with_what_to_do() {
    let app = App::of(Way::None, "exit 1", Module::Allowed);
    let h = view(&app);
    assert!(shows(&h, "An administrator installs it"));
    assert!(!is_on(&h, "eth0") && !is_on(&h, "Record"));
}

#[test]
fn a_password_not_entered_is_told() {
    let app = App::dismissed();
    let mut h = view(&app);
    h.get_by_label("eth0").click();
    until(&mut h, "Record is on", |h| is_on(h, "Record"));
    h.get_by_label("Record").click();
    until(&mut h, "the reason", |h| {
        shows(h, "The last capture ended: Nothing was captured, as nobody entered the password.")
    });
}
