//! The farm's lists and words, on made up dongles.

use super::*;
use portwright_api::{GuardTrip, MeterReading, PdSource, VbusMode, VbusState};
use sw_devices_api::{DeviceInfoOwned, DeviceState};
use sw_portwright::power::Power;
use sw_tree::live::Link;
use ww_api::prelude::MaxLen;
use ww_si::{Ampere, Millis, Volt};

macro_rules! text {
    ($text:expr) => {
        MaxLen::new($text.to_owned()).expect("a short text")
    };
}

fn device(key: &str, role: Option<&str>, state: DeviceState) -> DeviceInfoOwned {
    DeviceInfoOwned {
        key: sw_api_types::DeviceKeyOwned(text!(key)),
        product: text!("portwright"),
        serial: text!(key.rsplit(':').next().unwrap_or(key)),
        api: text!("portwright_api@0.3.0"),
        state,
        location: text!("usb 3-1"),
        label: None,
        role: role.map(|role| sw_api_types::RoleOwned(text!(role))),
        firmware: None,
        route: None,
        holder: None,
        mismatch: None,
    }
}

fn at(millis: u64) -> Millis<u64> {
    Millis::new(millis)
}

fn names(listing: &Listing) -> Vec<String> {
    listing.in_order().iter().map(|dongle| dongle.name().to_owned()).collect()
}

fn powered(vbus: VbusState) -> Power {
    Power {
        vbus: Some(vbus),
        mode: Some(VbusMode::ForceOn { max_voltage: Volt::milli(5_500) }),
        ..Power::default()
    }
}

#[test]
fn a_dongle_that_left_stays_with_its_role_until_it_is_forgotten() {
    let mut farm = Listing::default();
    farm.take([device("usb:1:1:A", Some("pw0"), DeviceState::Open)], at(0));
    // the hub names it without its role, then not at all
    farm.take([device("usb:1:1:A", None, DeviceState::Gone)], at(1_000));
    farm.take([], at(9_000));
    let left = farm.get("usb:1:1:A").expect("it stays");
    assert_eq!((left.name(), &left.presence), ("pw0", &Presence::Gone(at(1_000))), "since when it left first");
    farm.forget(&Host::Network("rack-a".to_owned()));
    assert!(farm.get("usb:1:1:A").is_some(), "it sat on another computer");
    farm.forget(&Host::Here);
    assert!(farm.get("usb:1:1:A").is_none());
    farm.take([device("usb:1:1:A", Some("pw3"), DeviceState::Open)], at(10_000));
    assert_eq!(names(&farm), ["pw3"]);
}

#[test]
fn tiles_go_by_computer_and_by_number() {
    let mut farm = Listing::default();
    let mut far = device("lan:rack", Some("pw1"), DeviceState::Open);
    far.location = text!("ws://rack-a:4000/pw");
    let mut other = device("usb:1:1:X", Some("meter"), DeviceState::Open);
    (other.product, other.api) = (text!("scale"), text!("scale_api@1.0.0"));
    let near = |serial: &str, role| device(serial, Some(role), DeviceState::Open);
    farm.take([far, near("usb:1:1:A", "pw10"), near("usb:1:1:B", "pw2"), other], at(0));
    assert_eq!(names(&farm), ["pw2", "pw10", "pw1"], "another kind of device is no tile");
    assert_eq!(farm.in_order()[2].host, Host::Network("rack-a".to_owned()));
}

#[test]
fn a_computer_is_named_by_its_address_without_the_port() {
    for (location, name) in [
        ("ws://192.168.1.7:80", "192.168.1.7"),
        ("ws://[fe80::1]:4000/a", "[fe80::1]"),
        ("ws://bench", "bench"),
        ("", "stand"),
    ] {
        let mut farm = Listing::default();
        let mut far = device("lan:stand", Some("pw0"), DeviceState::Open);
        far.location = text!(location);
        farm.take([far], at(0));
        assert_eq!(farm.in_order()[0].host, Host::Network(name.to_owned()), "{location}");
    }
}

#[test]
fn a_dongle_that_is_there_is_never_left_out_for_one_that_left() {
    let mut farm = Listing::default();
    let many = |state| (0..FARM_MAX.get()).map(move |n| device(&format!("usb:1:1:{n}"), None, state));
    farm.take(many(DeviceState::Open), at(0));
    farm.take([device("usb:1:1:new", None, DeviceState::Open)], at(5));
    assert_eq!(farm.in_order().len(), 64);
    assert!(farm.get("usb:1:1:new").is_some());
}

#[test]
fn a_dongle_stands_as_its_connection_and_its_plug_say() {
    let open = Presence::Open;
    let of = |presence: &Presence, link: Link, is_old, vbus| Standing::of(presence, (&link, is_old), &powered(vbus));
    assert_eq!(of(&open, Link::Live, false, VbusState::On), Standing::Live);
    let trip = Standing::Tripped(GuardTrip::OverCurrent);
    assert_eq!(of(&open, Link::Live, false, VbusState::Tripped(GuardTrip::OverCurrent)), trip);
    assert_eq!(trip.word(), "over-current");
    assert_eq!(of(&open, Link::Reading, false, VbusState::On), Standing::Reading);
    assert_eq!(of(&open, Link::Failed("no".to_owned()), true, VbusState::On), Standing::Old);
    assert_eq!(of(&open, Link::Away, false, VbusState::On), Standing::Gone, "never live on old values");
    assert_eq!(of(&Presence::Gone(at(0)), Link::Live, false, VbusState::On), Standing::Gone);
    let busy = of(&Presence::Busy(Some("bench.py".to_owned())), Link::Reading, false, VbusState::Off);
    assert_eq!(busy.reason(), "bench.py has it open.");
}

#[test]
fn a_switch_that_cannot_be_used_says_why() {
    let on = powered(VbusState::On);
    assert_eq!(Standing::Live.holds_switch(&on, None), None);
    assert_eq!(Standing::Fault.holds_switch(&on, None), None, "a cut plug is switched on again");
    let held = Power {
        pd_source: Some(PdSource::Source { max_current: Ampere::milli(500), sender_response: None }),
        ..on.clone()
    };
    for (why, says) in [
        (Standing::Live.holds_switch(&held, None), "PD source"),
        (
            Standing::Live.holds_switch(&on, Some("this firmware does not have it")),
            "firmware does not have it",
        ),
        (Standing::Old.holds_switch(&on, None), "too old"),
        (Standing::Live.holds_switch(&Power::default(), None), "Not read"),
    ] {
        assert!(why.as_ref().is_some_and(|why| why.contains(says)), "{why:?}");
    }
}

#[test]
fn a_filter_keeps_what_it_names() {
    let mut drawing = powered(VbusState::On);
    drawing.meter.reading = Some(MeterReading { vbus_in: Volt::milli(5_000), current: Ampere::milli(69) });
    let idle = powered(VbusState::On);
    assert!(Filter::Drawing.passes(&Standing::Live, &drawing, false));
    assert!(!Filter::Drawing.passes(&Standing::Live, &idle, false));
    assert!(!Filter::Drawing.passes(&Standing::Gone, &drawing, false), "its last value is no current now");
    assert!(Filter::Trouble.passes(&Standing::Gone, &idle, false));
    assert!(Filter::Trouble.passes(&Standing::Live, &idle, true));
    assert!(!Filter::Trouble.passes(&Standing::Live, &idle, false));
}

fn batch(act: Act) -> Batch {
    let target = |key: &str| Target {
        key: key.to_owned(),
        role: key.to_owned(),
        serial: key.to_owned(),
    };
    Batch::new(act, vec![target("a"), target("b"), target("c")])
}

fn keys(targets: &[Target]) -> Vec<&str> {
    targets.iter().map(|target| target.key.as_str()).collect()
}

#[test]
fn dongles_are_cut_one_after_another_and_one_refusal_stops_none() {
    let mut cut = batch(Act::Cut);
    assert_eq!(keys(&cut.next()), ["a"]);
    assert!(cut.next().is_empty(), "a has not answered");
    cut.settle("a", Outcome::Refused("held".to_owned()));
    assert_eq!(keys(&cut.next()), ["b"]);
    cut.settle("b", Outcome::Left);
    cut.settle("b", Outcome::Done);
    assert_eq!(keys(&cut.next()), ["c"]);
    assert!(!cut.is_over());
    cut.settle("c", Outcome::Done);
    assert!(cut.is_over());
    let outcomes: Vec<_> = cut.targets().iter().map(|(_, outcome)| outcome.clone()).collect();
    assert_eq!(outcomes, [Outcome::Refused("held".to_owned()), Outcome::Left, Outcome::Done]);
}

#[test]
fn dongles_are_cycled_at_the_same_moment() {
    let mut cycle = batch(Act::Cycle);
    assert_eq!(keys(&cycle.next()), ["a", "b", "c"]);
    assert!(cycle.targets().iter().all(|(_, outcome)| *outcome == Outcome::Asked));
    assert!(cycle.next().is_empty());
}
