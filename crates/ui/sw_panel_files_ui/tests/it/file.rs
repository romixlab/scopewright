//! The file: a change shows as it is saved, and a bad text names its line while the last good panel stays.

use crate::bench::{PATH, SUPPLY, open, put, with_supply};
use egui_kittest::kittest::Queryable as _;
use sw_panel_testkit::{Bench, shows, until};
use ww_si::Fixed;

#[test]
fn a_file_is_drawn_with_the_values_of_the_supply() {
    let (bench, supply) = with_supply("psu", SUPPLY);
    supply.measure(Fixed::new(4_987), Fixed::new(120));
    let mut h = open(&bench);
    until(&mut h, "the measured voltage", |h| shows(h, "Voltage: 4.987 V"));
    until(&mut h, "the measured current", |h| shows(h, "Current: 0.120 A"));
    for part in ["Set voltage", "Output on", "Course (trend)", "Restart", "Clear the log"] {
        assert!(shows(&h, part), "{part} is drawn");
    }
    supply.measure(Fixed::new(5_012), Fixed::new(120));
    until(&mut h, "the next value", |h| shows(h, "Voltage: 5.012 V"));
}

#[test]
fn an_edit_shows_on_save() {
    let (bench, _supply) = with_supply("psu", SUPPLY);
    let mut h = open(&bench);
    until(&mut h, "the panel", |h| shows(h, "Set voltage: 5.000"));
    put(&bench, PATH, &SUPPLY.replace("Set voltage", "Target"));
    until(&mut h, "the other name", |h| shows(h, "Target: 5.000"));
    assert!(!shows(&h, "Set voltage"), "the name before is gone");
}

#[test]
fn a_bad_text_names_its_line_and_keeps_the_last_good_panel() {
    let (bench, supply) = with_supply("psu", SUPPLY);
    let mut h = open(&bench);
    until(&mut h, "the panel", |h| shows(h, "Set voltage: 5.000"));
    put(&bench, PATH, &SUPPLY.replace("digits=4", "digit=4"));
    // the reading is on line 10
    until(&mut h, "the line", |h| shows(h, "line 10, column "));
    assert!(shows(&h, "The panel shown is the last one without an error."));
    supply.measure(Fixed::new(3_300), Fixed::new(0));
    until(&mut h, "the old panel to go on", |h| shows(h, "Voltage: 3.300 V"));
    put(&bench, PATH, SUPPLY);
    until(&mut h, "the trouble to go", |h| !shows(h, "line 10, column "));
}

#[test]
fn a_file_that_was_never_good_says_why() {
    let bench = Bench::start();
    put(&bench, PATH, "panel supply title=\"Bench supply\" {\n");
    let mut h = open(&bench);
    until(&mut h, "the trouble", |h| shows(h, "files/panels/supply.kdl, line "));
    assert!(h.query_by_label("Allow this panel").is_none(), "there is no panel to allow");
}

#[test]
fn the_text_is_one_click_away() {
    let (bench, _supply) = with_supply("psu", SUPPLY);
    let mut h = open(&bench);
    until(&mut h, "the panel", |h| shows(h, "Set voltage: 5.000"));
    h.get_by_label("Text").click_accesskit();
    until(&mut h, "the text", |h| shows(h, "psu.output.voltage"));
    h.get_by_label("Panel").click_accesskit();
    until(&mut h, "the panel again", |h| shows(h, "Set voltage: 5.000"));
}
