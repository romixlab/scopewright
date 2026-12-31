//! Filters over the fields of an item (TL-380), from their text to what passes.

use sw_filter::{Kind, Named, Names, Value};
use sw_script::Language as _;
use sw_script_rhai::Rhai;

/// The names of a frame whose `load` nobody declared the kind of.
struct Frame;

impl Names for Frame {
    fn find(&self, name: &str) -> Option<Named> {
        Some(Named::Field(match name {
            "id" => Kind::Natural,
            "offset" => Kind::Whole,
            "EngineSpeed" => Kind::Real,
            "extended" => Kind::Flag,
            "data" => Kind::Bytes,
            "name" => Kind::Text,
            "load" => Kind::Any,
            "header.source" => Kind::Ipv4,
            "body" => return Some(Named::Layer),
            _ => return None,
        }))
    }
}

const ITEM: [(&str, Value<'_>); 8] = [
    ("id", Value::Whole(0x123)),
    ("offset", Value::Whole(-4)),
    ("extended", Value::Flag(false)),
    ("data", Value::Bytes(&[1, 0xA0, 0xFF])),
    ("name", Value::Text("Motor")),
    ("load", Value::Real(0.25)),
    ("header.source", Value::Bytes(&[192, 0, 2, 1])),
    ("EngineSpeed", Value::Real(3000.5)),
];

fn passes(text: &str, item: &[(&str, Value<'_>)]) -> bool {
    let filter = Rhai.filter(text, &Frame).unwrap_or_else(|error| panic!("{text}: {error}"));
    let mut found = filter.found();
    for (name, value) in item {
        found.named(name, value);
    }
    filter.holds(&found)
}

#[test]
fn an_expression_is_answered_by_the_fields_of_an_item() {
    for text in [
        "",
        "id == 0x123 && EngineSpeed > 3000",
        "3000 < EngineSpeed",
        "offset == -4 && offset < 0",
        "offset in -5..=-3",
        "id in [1, 0x123]",
        "id in [1, 0x100..0x124]",
        "!(id in 0x100..0x123)",
        "id !in [1, 2]",
        "EngineSpeed in 3000..=3001",
        "load == 0.25 || id == 1",
        "extended == false && !extended",
        r#"data.contains("a0:ff") && data == "01:a0:ff""#,
        r#"name == "Motor" && name.contains("oto") && "tor" in name"#,
        r#"header.source == "192.0.2.0/24""#,
        "header.source",
    ] {
        assert!(passes(text, &ITEM), "{text} passes");
    }
    for text in ["id != 0x123", "EngineSpeed <= 3000", "extended", r#"load == "0.25""#, r#"name.contains("motor")"#, "body"] {
        assert!(!passes(text, &ITEM), "{text} does not pass");
    }
}

#[test]
fn a_field_an_item_lacks_passes_no_comparison() {
    let without = ITEM.split_last().expect("some").1;
    for text in ["EngineSpeed", "EngineSpeed != 1", "EngineSpeed > 0", "EngineSpeed in 0..=9000"] {
        assert!(!passes(text, without), "{text}");
    }
    assert!(passes("!(EngineSpeed > 0)", without));
}

#[test]
fn a_wrong_text_says_where_and_why() {
    let wrong = |text: &str| {
        let error = Rhai.filter(text, &Frame).expect_err(text);
        (error.at().get(), error.to_string())
    };
    assert_eq!(wrong("id == 1 && speed > 1"), (11, "no filter, at byte 11: no field is called speed".to_owned()));
    assert_eq!(wrong("id == -1"), (6, "no filter, at byte 6: a whole number is expected, as 53 or 0x35".to_owned()));
    assert_eq!(wrong("id in 5..=2").1, "no filter, at byte 7: this range ends before it begins");
    assert_eq!(wrong("body == 1").1, "no filter, at byte 0: body is a layer, which has no value");
    assert_eq!(wrong("id = 5").1, "no filter, at byte 0: a filter is one expression, as id == 5, with == for equal");
    assert_eq!(wrong("header.source == 5").0, 17);
    // each letter before it has two bytes
    assert_eq!(wrong(r#"name == "éé" && spee"#).0, 18);
    assert!(wrong("id == ").1.starts_with("no filter, at byte "));
    let deep = format!("{}id{}", "!(".repeat(40), ")".repeat(40));
    assert!(Rhai.filter(&deep, &Frame).is_err());
    assert!(Rhai.filter(&" ".repeat(sw_filter::TEXT_MAX + 1), &Frame).is_err());
}

#[test]
fn a_leaf_that_is_no_test_of_one_field_is_refused_with_its_place() {
    for (text, at) in [("id == 1 && id + 1 == 2", 18), ("id == offset", 3), ("id == 1 && name.len() == 5", 22), ("print(id)", 0)] {
        let error = Rhai.filter(text, &Frame).expect_err(text);
        assert!(error.to_string().starts_with("this version does not filter by calculations"), "{text}: {error}");
        assert_eq!(error.at().get(), at, "{text}");
    }
}

#[test]
fn a_text_valid_for_packets_means_the_same_in_both_languages() {
    for text in ["udp.port == 53 && ip", "udp.port==0x35||tcp", "!(udp.port > 53)", "udp.port != 80", "ip.flags.df && udp"] {
        let packets = sw_net::Filter::parse(text).unwrap_or_else(|error| panic!("{text}: {error}"));
        let expression = Rhai.filter(text, &sw_net::PacketNames).unwrap_or_else(|error| panic!("{text}: {error}"));
        assert_eq!(packets, sw_net::Filter::from(expression), "{text}");
    }
}
