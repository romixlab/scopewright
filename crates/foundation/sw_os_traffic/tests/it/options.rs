//! What a module asks of a capture, as bytes.

use sw_os_traffic::{Ask, AskError, Options, Reach, SOURCES_MAX, STEPS_MAX, Source, Times, filter};
use ww_si::Bytes;

fn some() -> Options {
    Options {
        snap: Bytes::new(96),
        buffer: Bytes::new(1 << 20),
        filter: filter("tcp port 443").expect("a filter"),
        times: Times::Card,
    }
}

#[test]
fn they_are_read_as_written() {
    for options in [some(), Options::default()] {
        assert_eq!(Options::from_bytes(&options.to_bytes()), Some(options));
    }
}

#[test]
fn anything_else_is_refused() {
    let good = some().to_bytes();
    for cut in 0..good.len() {
        // cut between two steps it is a shorter filter, which the kernel checks
        let is_whole = cut > 11 && (cut - 11) % 8 == 0;
        assert_eq!(Options::from_bytes(&good[..cut]).is_some(), is_whole, "{cut} bytes");
    }
    // the form, a clock that is not known, a filter without steps, no bytes kept, and too large a buffer
    for (at, byte) in [(0, 2), (1, 2), (2, 0), (10, 0xff)] {
        let mut bad = good.clone();
        bad[at] = byte;
        assert_eq!(Options::from_bytes(&bad), None, "byte {at}");
    }
    let mut nothing_kept = good.clone();
    nothing_kept[3..7].fill(0);
    assert_eq!(Options::from_bytes(&nothing_kept), None);
    let mut long = good;
    long.resize(11 + 8 * (STEPS_MAX + 1), 0);
    assert_eq!(Options::from_bytes(&long), None);
}

#[test]
fn a_source_has_one_name() {
    for id in ["eth0", "usb:0", "usb:12"] {
        assert_eq!(Source::of_id(id).map(|source| source.id()).as_deref(), Some(id));
    }
    for id in ["", "usb:", "usb:01", "usb:x", "a b", "../x", "usb:70000", "--card"] {
        let source = Source::of_id(id);
        assert!(source.is_none() || id == "--card", "{id}: {source:?}");
    }
}

fn values(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn what_a_person_agrees_to_is_read_as_written() {
    for (of, reach) in [
        (&["eth0", "usb:1", "reach:all"][..], Reach::All),
        (&["lo"], Reach::Own),
        (&[], Reach::Own),
    ] {
        let ask = Ask::of_values(&values(of)).expect("they are good");
        assert_eq!((ask.reach, ask.values()), (reach, values(of)));
        // the options of a module change neither
        let request = some().of(ask.clone());
        assert_eq!((request.sources, request.reach), (ask.sources, ask.reach));
    }
}

#[test]
fn each_wrong_value_is_named() {
    let wrong = |of: &[&str]| Ask::of_values(&values(of)).err();
    assert_eq!(wrong(&["../x"]), Some(AskError::NoSource("../x".into())));
    assert_eq!(wrong(&["reach:own"]), Some(AskError::NoSource("reach:own".into())));
    assert_eq!(wrong(&["lo", "lo"]), Some(AskError::Twice("lo".into())));
    assert_eq!(wrong(&["reach:all", "reach:all"]), Some(AskError::Twice("reach:all".into())));
    let many: Vec<String> = (0..=SOURCES_MAX).map(|at| format!("usb:{at}")).collect();
    assert_eq!(Ask::of_values(&many), Err(AskError::TooMany));
}
