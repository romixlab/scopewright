//! Which device a panel works with, and what it shows without one.

use crate::bench::{PATH, SUPPLY, is_off, open, open_allowed, put, with_supply};
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use sw_fake_device::FakeSupply;
use sw_panel_testkit::{Bench, shows, until};
use ww_si::Fixed;

const ABSENT: &str = "No device with the API sw_fake_device is connected";

#[test]
fn without_its_device_every_part_is_off_with_the_reason() {
    let bench = Bench::start();
    put(&bench, PATH, SUPPLY);
    let mut h = open(&bench);
    until(&mut h, "the reason", |h| shows(h, ABSENT));
    for control in ["Set voltage", "Output on", "Restart"] {
        assert!(is_off(&h, control), "{control}");
    }
    let supply = Arc::new(FakeSupply::new());
    bench.commands.mount("psu", supply).expect("the role is free");
    until(&mut h, "the supply that came", |h| shows(h, "Set voltage: 5.000"));
    assert!(!shows(&h, ABSENT));
}

#[test]
fn a_device_that_leaves_keeps_its_last_values_and_takes_none() {
    let (bench, supply) = with_supply("psu", SUPPLY);
    supply.measure(Fixed::new(4_987), Fixed::new(0));
    let mut h = open_allowed(&bench);
    until(&mut h, "the value", |h| shows(h, "Voltage: 4.987 V"));
    bench.commands.unmount("psu");
    until(&mut h, "the controls to be off", |h| is_off(h, "Set voltage"));
    bench.commands.mount("psu", supply).expect("the role is known");
    until(&mut h, "the controls to be back", |h| !is_off(h, "Set voltage"));
}

#[test]
fn of_two_the_person_picks_one() {
    let (bench, _left) = with_supply("left", SUPPLY);
    let right = Arc::new(FakeSupply::new());
    right.measure(Fixed::new(9_000), Fixed::new(0));
    bench.commands.mount("right", right).expect("the role is free");
    let mut h = open(&bench);
    until(&mut h, "the question which", |h| {
        shows(h, "Several devices have the API sw_fake_device: choose one")
    });
    h.get_by_label("right").click_accesskit();
    until(&mut h, "the values of the one picked", |h| shows(h, "Voltage: 9.000 V"));
}
