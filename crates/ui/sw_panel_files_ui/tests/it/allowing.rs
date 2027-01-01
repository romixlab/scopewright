//! A panel file sets nothing before the person allowed it with the list of what it sets.

use crate::bench::{PATH, SUPPLY, allow, is_off, open, open_allowed, put, with_supply};
use egui_kittest::kittest::Queryable as _;
use sw_panel_testkit::{shows, until};
use ww_si::Fixed;

#[test]
fn a_panel_shows_its_list_and_sets_nothing_before_the_yes() {
    let (bench, supply) = with_supply("psu", SUPPLY);
    supply.measure(Fixed::new(4_987), Fixed::new(0));
    let mut h = open(&bench);
    until(&mut h, "the values", |h| shows(h, "Voltage: 4.987 V"));
    for line in [
        "sets output.voltage of psu (sw_fake_device)",
        "calls restart of psu (sw_fake_device)",
    ] {
        assert!(shows(&h, line), "{line}");
    }
    for control in ["Set voltage", "Output on", "Restart", "Clear the log"] {
        assert!(is_off(&h, control), "{control}");
    }
    h.get_by_label("Output on").click_accesskit();
    h.run_steps(5);
    assert!(!supply.is_enabled());
    allow(&mut h);
    until(&mut h, "the controls", |h| !is_off(h, "Output on"));
}

#[test]
fn the_permission_stays_and_another_list_asks_again() {
    let (bench, _supply) = with_supply("psu", SUPPLY);
    drop(open_allowed(&bench));
    let mut h = open(&bench);
    until(&mut h, "the values", |h| shows(h, "Set voltage: 5.000"));
    assert!(h.query_by_label("Allow this panel").is_none(), "it was allowed before");

    let (reading, field) = (
        r#"reading i of="psu.output.measured_current" label="Current" warn-above=(A)2.5"#,
        r#"field i to="psu.output.current_limit" label="Limit""#,
    );
    put(&bench, PATH, &SUPPLY.replace(reading, field));
    until(&mut h, "the other list", |h| shows(h, "new: sets output.current_limit of psu"));
    assert!(!shows(&h, "new: sets output.voltage"), "what was allowed is not new");
    assert!(is_off(&h, "Set voltage"), "the whole list is asked about");
    put(&bench, PATH, SUPPLY);
    until(&mut h, "the list before", |h| h.query_by_label("Allow this panel").is_none());
}
