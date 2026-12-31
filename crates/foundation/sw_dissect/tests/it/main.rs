//! Frames dissected, each told as text.

mod arp;
mod corpus;
mod fuzzed;
mod icmp;
mod ipv6;
mod tcp;
mod told;
mod udp;
mod usb;
mod vlan;

use std::collections::BTreeSet;
use sw_dissect::{DISSECTORS, TRACKS};

#[test]
fn every_field_begins_with_its_layer_and_no_two_are_the_same() {
    let mut names = BTreeSet::new();
    for dissector in DISSECTORS {
        for field in dissector.fields {
            let is_of_layer = field.name.strip_prefix(dissector.name).is_some_and(|rest| rest.starts_with('.'));
            assert!(is_of_layer, "{} of {}", field.name, dissector.name);
            assert!(names.insert(field.name), "{} twice", field.name);
        }
    }
    assert!(
        sw_dissect::fields().all(|field| field.aliases.iter().all(|alias| !names.contains(alias))),
        "an alias is a field"
    );
}

#[test]
fn no_two_dissectors_claim_the_same() {
    let claims: Vec<_> = DISSECTORS.iter().flat_map(|dissector| dissector.claims).collect();
    for (at, claim) in claims.iter().enumerate() {
        assert!(!claims.iter().skip(at + 1).any(|other| other == claim), "{claim:?} twice");
    }
}

#[test]
fn every_track_holds_a_type_a_run_carries() {
    for port in TRACKS {
        let krate = port.item.defined.expect("the crate defines it");
        let items = ww_self::snapshot::decode(krate.bundle).expect("the bundle decodes");
        let krate = krate.version.make_owned();
        assert!(ww_self::inline::find_type(&items, &krate, &port.item.path).is_some(), "{}", port.item.path);
    }
}
