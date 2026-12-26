//! Looks (SCR-12): what a script says of an item, the words it may use, and its limits.

use eventfull_show_api::{Colour, Severity, ShownItemOwned, ShownValueOwned, SummaryOwned};
use std::sync::Arc;
use sw_items::script::{FieldValueOwned, SCRIPT_ITEM_PATH, ScriptFieldOwned, ScriptItemOwned, Verdict};
use sw_items::{ITEMS_CRATE, script};
use sw_script::{Fault, FaultKind, Go, Language, Limits, Look, Table, Value, items};
use sw_script_api::ScriptUse;
use sw_script_rhai::Rhai;
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_quantity::parse_quantity;
use ww_si::Count;

fn look(text: &str) -> Result<Box<dyn Look>, Fault> {
    Rhai.look(text, &Limits::default(), Arc::new(|| Go::On))
}

fn quantity(text: &str) -> Value {
    Value::Quantity(parse_quantity(text, None).expect("a quantity"))
}

fn item() -> Value {
    Value::Map(vec![
        ("title".to_owned(), Value::Text("GPGGA".to_owned())),
        ("ok".to_owned(), Value::Flag(false)),
        ("level".to_owned(), quantity("3.3 V")),
        ("bytes".to_owned(), Value::Bytes(vec![0x24, 0x47])),
    ])
}

/// What `show` with the body `body` says of [item].
fn show(body: &str) -> Result<ShownItemOwned, Fault> {
    let mut shown = look(&format!("fn show(item) {{ {body} }}"))?.show(vec![item()])?;
    Ok(shown.items.pop().expect("one item"))
}

#[test]
fn a_look_says_all_there_is_to_say_of_an_item() {
    let text = r#"#{
        label: item.title,
        short: "G",
        colour: "teal",
        severity: if item.ok { "normal" } else { "error" },
        row: "gps",
        value: item.level,
        details: [["Level", item.level], ["Bytes", hex(item.bytes)], ["Good", item.ok], ["Count", 2], ["None", ()]],
    }"#;
    let shown = show(text).expect("it is shown");
    assert_eq!((shown.label.as_str(), shown.short.as_str()), ("GPGGA", "G"));
    assert_eq!((shown.colour, shown.severity), (Some(Colour::Teal), Severity::Error));
    assert_eq!(shown.row.as_deref(), Some("gps"));
    assert_eq!(shown.value, Some(ShownValueOwned { number: f64::from(3.3_f32), unit: "V".to_owned() }));
    let rows: Vec<_> = shown.details.iter().map(|row| (row.name.as_str(), row.value.as_str(), row.unit.as_str())).collect();
    let expected = [
        ("Level", "3.3", "V"),
        ("Bytes", "2447", ""),
        ("Good", "no", ""),
        ("Count", "2", ""),
        ("None", "", ""),
    ];
    assert_eq!(rows, expected, "in the order they are written");
}

#[test]
fn a_label_is_enough_and_unit_leaves_a_name_out() {
    let shown = show("#{ label: \"a\", colour: (), row: () }").expect("it is shown");
    assert_eq!(shown, ShownItemOwned::of("a"));
}

#[test]
fn a_wrong_word_is_told_with_those_there_are() {
    for (body, says) in [
        ("#{ label: \"a\", color: \"red\" }", "colour"),
        ("#{ label: \"a\", colour: \"#ff0000\" }", "blue, purple, green, teal, brown, grey"),
        ("#{ label: \"a\", severity: \"bad\" }", "normal, warning or error"),
        ("#{ label: 5 }", "no text"),
        ("#{ short: \"a\" }", "no `label`"),
        ("#{ label: \"a\", value: \"5\" }", "no number"),
        ("#{ label: \"a\", details: #{ a: 1 } }", "[name, value]"),
        ("#{ label: \"a\", details: [[\"a\"]] }", "[name, value]"),
        ("#{ label: \"a\", details: [[\"a\", item.bytes]] }", "hex(data)"),
        ("5", "no map"),
    ] {
        let fault = show(body).expect_err("it is wrong");
        assert_eq!(fault.kind, FaultKind::Script, "{body}: {fault}");
        assert!(fault.message.contains(says), "{body}: {fault}");
    }
}

#[test]
fn a_look_keeps_nothing_between_two_items() {
    show("this.count = 1; #{ label: \"a\" }").expect_err("there is no `this`");
    let mut look = look("fn show(item) { item.title += \"x\"; #{ label: item.title } }").expect("it is a look");
    for _ in 0..2 {
        let shown = look.show(vec![item(), item()]).expect("they are shown");
        assert!(shown.items.iter().all(|item| item.label == "GPGGAx"), "{shown:?}");
    }
}

#[test]
fn an_item_has_fewer_steps_than_a_group() {
    let long = "let a = 0; while a < 30000 { a += 1; }";
    let text = format!("fn show(item) {{ {long} #{{ label: \"a\" }} }} fn summary(items, count) {{ {long} [[\"n\", count]] }}");
    let mut look = look(&text).expect("it is a look");
    let fault = look.show(vec![item()]).expect_err("it is too long");
    assert_eq!(fault.kind, FaultKind::Limit, "{fault}");
    assert!(fault.message.contains("too many steps"), "{fault}");
    let summary = look.summary(vec![item()], Count::new(7)).expect("a group has more");
    assert_eq!(summary.rows[0].value, "7");
}

#[test]
fn a_look_without_a_summary_has_an_empty_one() {
    let mut look = look("fn show(item) { #{ label: \"a\" } }").expect("it is a look");
    assert_eq!(look.summary(vec![item()], Count::new(1)), Ok(SummaryOwned::default()));
}

#[test]
fn a_look_that_is_stopped_ends() {
    let mut look = Rhai
        .look("fn show(item) { loop { } }", &Limits::default(), Arc::new(|| Go::End))
        .expect("it compiles");
    assert_eq!(look.show(vec![item()]).expect_err("it is stopped").kind, FaultKind::Stopped);
}

#[test]
fn a_text_without_show_is_no_look() {
    assert!(look("fn feed(chunk, out) { }").err().expect("it is none").message.contains("show(item)"));
    let checked = Rhai.check("fn feed(chunk, out) { }", ScriptUse::Look, &Table::default());
    assert!(checked.findings.iter().any(|found| found.message.contains("show(item)")), "{:?}", checked.findings);
}

#[test]
fn an_item_of_a_decoder_has_its_values_by_name() {
    let field = |name: &str, value| ScriptFieldOwned { name: MaxLen::new(name.to_owned()).expect("a name"), value };
    let unit = |unit: &str| MaxLen::new(unit.to_owned()).expect("a unit");
    let decoded = ScriptItemOwned {
        title: MaxLen::new("GPGGA".to_owned()).expect("a title"),
        verdict: Verdict::Bad,
        values: MaxLen::new(vec![
            field("height", FieldValueOwned::Number { value: 12.5, unit: unit("m") }),
            field("fields", FieldValueOwned::Integer { value: 14, unit: unit("") }),
            field("title", FieldValueOwned::Flag(true)),
        ])
        .expect("few"),
        bytes: MaxLen::new(vec![1, 2]).expect("few"),
    };
    let payload = decoded.to_ww_bytes_owned().expect("it encodes");
    let Some(Value::Map(fields)) = items::shown(ITEMS_CRATE, SCRIPT_ITEM_PATH, &payload) else {
        panic!("a map")
    };
    let expected = [
        ("title", Value::Text("GPGGA".to_owned())),
        ("ok", Value::Flag(false)),
        ("bytes", Value::Bytes(vec![1, 2])),
        ("height", quantity("12.5 m")),
        ("fields", Value::Integer(14)),
    ];
    assert_eq!(fields, expected.map(|(name, value)| (name.to_owned(), value)), "its own names win");
    assert_eq!(items::shown("another_crate", script::SCRIPT_ITEM_PATH, &payload), None);
}
