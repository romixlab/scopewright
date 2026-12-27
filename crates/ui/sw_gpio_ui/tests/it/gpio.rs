//! The GPIO panel on the mock dongle: it shows its pins and sets them as clicked.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_mock_portwright::MockPortwright;
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};

/// The mock's header in a panel, read: its pins are `H0` to `H3`, all off but the UART's `H1` and `H2`.
fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("gpio-bank", "gpio[1]", vec2(420.0, 460.0));
    until(&mut h, "the last pin", |h| shows(h, "H3 mode: Off") && shows(h, "portwright0: live"));
    h
}

/// Clicks the item `label` of the header's first pin: its controls are the first ones of the window.
fn click(h: &Harness<'_, Opened>, label: &str) {
    h.get_all_by_label(label).next().expect("the first pin has the item").click();
}

/// A bench whose signals are at 3.3 V.
fn powered() -> Bench {
    let mock = MockPortwright::start();
    mock.with(|state| state.vio_mv = 3_300);
    Bench::on(mock)
}

#[test]
fn it_shows_the_pins_of_the_bank() {
    let bench = powered();
    let mut h = open(&bench);
    assert!(shows(&h, "Header"));
    assert!(shows(&h, "signal level: 3.300 V"));
    assert!(shows(&h, "H0 level –"), "a pin that is off has no level");
    until(&mut h, "the level of a pin the UART holds", |h| shows(h, "H1 level 1"));
    until(&mut h, "the rest of the picture", |h| shows(h, "H2 level 0") && shows(h, "H3 speed: Slow"));
    h.snapshot_options("gpio", &snapshot_options());
}

#[test]
fn a_click_sets_mode_and_level() {
    let bench = powered();
    let mut h = open(&bench);
    assert!(shows(&h, "H0 drive: –"));
    click(&h, "Out");
    until(&mut h, "an output", |h| shows(h, "H0 is an output.") && shows(h, "H0 mode: Out"));
    until(&mut h, "its first level", |h| shows(h, "H0 drive: 0"));
    click(&h, "1");
    until(&mut h, "a high", |h| shows(h, "H0 drive: 1") && shows(h, "H0 level 1"));
}

#[test]
fn a_click_sets_the_pull_of_an_input() {
    let bench = powered();
    let mut h = open(&bench);
    assert!(shows(&h, "H0 pull: –"), "a pin that is off uses no pull");
    click(&h, "In");
    until(&mut h, "an input", |h| shows(h, "H0 mode: In") && shows(h, "H0 pull: none"));
    click(&h, "up");
    until(&mut h, "a pull-up", |h| shows(h, "H0 pull: up") && shows(h, "H0 level 1"));
    // a reading of the pin can come before the answer
    until(&mut h, "the answer", |h| shows(h, "H0 is pulled up."));
}

#[test]
fn a_pin_another_function_holds_keeps_its_row_without_controls() {
    let bench = powered();
    let h = open(&bench);
    assert!(shows(&h, "held by another function"));
    let has_mode = ["H0 mode", "H1 mode", "H2 mode", "H3 mode"].map(|mode| shows(&h, mode));
    assert_eq!(has_mode, [true, false, false, true], "H1 and H2 are the UART's: no mode to click");
    assert!(shows(&h, "H1 drive: –"));
}

#[test]
fn a_refusal_shows_the_dongles_reason() {
    // no signal voltage: the plug's lines cannot be driven
    let bench = Bench::start();
    let mut h = bench.open("gpio-bank", "gpio[0]", vec2(420.0, 400.0));
    until(&mut h, "the pins", |h| shows(h, "SBU2 mode: Off") && shows(h, "portwright0: live"));
    click(&h, "Out");
    until(&mut h, "the reason", |h| shows(h, "No power on"));
    assert!(shows(&h, "SBU1 mode: Off"), "nothing shows as done");
}

#[test]
fn it_keeps_the_last_values_of_a_dongle_that_left() {
    let bench = powered();
    let mut h = open(&bench);
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "H3 mode: Off"));
    bench.plug();
    until(&mut h, "the dongle to be back", |h| !shows(h, "Not connected."));
}

/// Whether the control `label` takes a click now.
fn takes_input(h: &Harness<'_, Opened>, label: &str) -> bool {
    !h.get_by_label(label).accesskit_node().is_disabled()
}

/// The time after which the mark comes is tested in `sw_panels`.
#[test]
fn a_dongle_that_does_not_answer_shows_that_it_was_asked() {
    let bench = powered();
    let mut h = open(&bench);
    bench.mock.stuck(true);
    click(&h, "Medium");
    h.step();
    assert!(takes_input(&h, "H0 speed"), "not at once");
    until(&mut h, "the mark of a request on its way", |h| !takes_input(h, "H0 speed"));
}
