//! What needs a yes is asked for before it is sent, in every panel (DEV-34).

use egui::vec2;
use sw_panel_testkit::{Bench, shows, until};

#[test]
fn a_panel_just_opened_asks_nothing() {
    let bench = Bench::start();
    let mut h = bench.open("portwright-meter", "meter", vec2(420.0, 500.0));
    until(&mut h, "the meter to be read", |h| shows(h, "current: "));
    assert!(!shows(&h, "Cancel"), "no question without a request");
}
