//! The filters of lanes in the scripts' language (TL-380): what the fields of a lane let a text say.

use std::sync::Arc;
use sw_lane_filter::{Fields, Keep, Offered};
use sw_script_rhai::Rhai;

/// An engine with a speed of a quarter of the raw number, and a gear with names.
const ENGINE: &str = r#"
BO_ 291 Engine: 4 ECU
 SG_ EngineSpeed : 0|16@1+ (0.25,0) [0|16000] "rpm" ECU
 SG_ Gear : 16|8@1+ (1,0) [0|8] "" ECU
BO_ 512 Motor: 2 ECU
 SG_ EngineSpeed : 0|16@1+ (1,0) [0|16000] "rpm" ECU
VAL_ 291 Gear 0 "Park" 1 "Drive" ;
"#;

#[test]
fn a_name_no_field_has_is_refused_at_its_place() {
    let fields = Fields::can(None);
    let error = fields.check("id == 1 && EngineSpeed > 3000", Some(&Rhai)).expect_err("no file names the signal");
    assert_eq!(error.at().get(), 11);
    assert!(fields.check("id == 1", Some(&Rhai)).is_ok(), "the frame's own fields are there without a file");
    assert!(fields.check("id == 1", None).is_err(), "an app without scripts reads no expression");
}

#[test]
fn packets_take_both_languages_and_the_better_error() {
    let fields = Fields::packets();
    for text in ["tcp.port == 443", "arp or icmp", "ip.addr == 192.0.2.0/24", "tcp.port in [80, 443]"] {
        assert!(fields.check(text, Some(&Rhai)).is_ok(), "{text}");
    }
    let error = fields.check("tcp.port == 443 && tcp.prot == 1", Some(&Rhai)).expect_err("no such field");
    assert_eq!(error.at().get(), 19);
}

#[test]
fn every_example_is_a_filter_and_every_name_is_offered_once() {
    let database = Arc::new(sw_dbc::parse(ENGINE.as_bytes()));
    for fields in [Fields::packets(), Fields::can(None), Fields::can(Some(database))] {
        for text in fields.examples() {
            fields.check(&text, Some(&Rhai)).unwrap_or_else(|error| panic!("{text}: {error}"));
        }
        let mut names: Vec<&str> = fields.offered().iter().map(|offered| offered.name.as_str()).collect();
        let all = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all);
    }
}

#[test]
fn a_filter_track_takes_the_range_of_one_number_or_flag() {
    let fields = Fields::numbers(vec![
        Offered::number("frame.id.Standard", ""),
        Offered::number("peak", "V"),
        Offered::flag("cut"),
    ]);
    for text in fields.examples() {
        fields.check_track(&text, Some(&Rhai)).unwrap_or_else(|error| panic!("{text}: {error}"));
    }
    let keep = |text: &str| fields.as_track(text, Some(&Rhai));
    let range = |field: &str, above, below| Ok(Keep::Range { field: field.to_owned(), above, below });
    assert_eq!(keep("peak > 0.5 && peak < 2"), range("peak", Some(0.5), Some(2.0)));
    assert_eq!(keep("frame.id.Standard > 255"), range("frame.id.Standard", Some(255.0), None));
    assert_eq!(keep("cut == true"), range("cut", Some(0.0), Some(2.0)));
    for text in ["peak > 1 || peak < 0", "peak > 1 && cut == true", "peak != 1"] {
        assert!(fields.check(text, Some(&Rhai)).is_ok(), "a filter of a lane: {text}");
        assert!(fields.check_track(text, Some(&Rhai)).is_err(), "no range of one field: {text}");
    }
    let unknown = fields.check_track("peak > 1 && volts > 1", Some(&Rhai)).expect_err("no such field");
    assert_eq!(unknown.at().get(), 12);
}
