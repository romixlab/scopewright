//! What is refused, and where the error points.

use crate::{BOARD, NAMES};
use std::fmt::Write as _;
use sw_pcb::{BOARD_BYTES_MAX, File, PICTURE_BYTES_MAX, PcbError, Why, read};

/// Why the made-up board is refused with `new` in place of `old` in its snapshot.
fn board(old: &str, new: &str) -> PcbError {
    assert!(BOARD.contains(old), "the board has no {old}");
    read(&BOARD.replacen(old, new, 1), Some(NAMES)).expect_err("a refusal")
}

/// The same for its picture file.
fn names(old: &str, new: &str) -> PcbError {
    assert!(NAMES.contains(old), "the names have no {old}");
    read(BOARD, Some(&NAMES.replacen(old, new, 1))).expect_err("a refusal")
}

/// The line of the first `text` in `file`.
fn line_of(file: &str, text: &str) -> Option<u32> {
    let at = file.lines().position(|line| line.contains(text))?;
    u32::try_from(at + 1).ok()
}

#[test]
fn a_text_that_is_too_long() {
    let long = " ".repeat(BOARD_BYTES_MAX + 1);
    let refused = read(&long, None).expect_err("a refusal");
    assert_eq!(refused.why, Why::TooLong { bytes_max: BOARD_BYTES_MAX });
    let refused = read(BOARD, Some(&" ".repeat(PICTURE_BYTES_MAX + 1))).expect_err("a refusal");
    assert_eq!((refused.file, refused.why), (File::Picture, Why::TooLong { bytes_max: PICTURE_BYTES_MAX }));
}

#[test]
fn a_newer_layout_is_told_from_a_broken_file() {
    let refused = read("format = 2\nboards = []", None).expect_err("a refusal");
    assert_eq!(refused.why, Why::Format { met: 2 });
    assert_eq!(refused.to_string(), "the board file: it has format 2, and this version reads format 1");
}

#[test]
fn a_broken_line_is_named() {
    let refused = board("at = [26.0, 10.0]", "at = [26.0, ]]");
    assert!(matches!(refused.why, Why::Toml(_)), "{refused}");
    assert_eq!(refused.line, line_of(BOARD, "at = [26.0, 10.0]"));
    let refused = names("carries = \"ground\"", "carries = \"water\"");
    assert_eq!((refused.file, refused.line), (File::Picture, line_of(NAMES, "carries = \"ground\"")));
}

#[test]
fn a_key_that_the_picture_file_does_not_know() {
    let refused = names("about = \"The supply.\"", "tells = \"The supply.\"");
    assert!(matches!(refused.why, Why::Toml(_)), "{refused}");
    assert_eq!(refused.line, line_of(NAMES, "The supply."));
}

#[test]
fn a_name_that_the_board_does_not_have() {
    let refused = names("ref = \"J2\"", "ref = \"J9\"");
    assert_eq!(refused.why, Why::NoPart { part: "J9".to_owned() });
    assert_eq!(refused.line, line_of(NAMES, "ref = \"J2\""));
    assert!(refused.to_string().ends_with("the board has no part J9"), "{refused}");
    let refused = names("net = \"GND\"", "net = \"GNDA\"");
    assert_eq!(refused.why, Why::NoNet { net: "GNDA".to_owned() });
    let refused = names("number = \"4\"", "number = \"5\"");
    assert_eq!(refused.why, Why::NoPin { part: "J1".to_owned(), number: "5".to_owned() });
    let refused = names("TP*", "TX*");
    assert_eq!(refused.why, Why::NoPart { part: "TX*".to_owned() });
}

#[test]
fn a_part_on_the_side_that_is_not_shown() {
    let refused = names("ref = \"J2\"", "ref = \"U2\"");
    assert_eq!(refused.why, Why::OtherSide { part: "U2".to_owned() });
}

#[test]
fn what_is_there_twice() {
    let refused = board("ref = \"R1\"", "ref = \"U1\"");
    assert_eq!(refused.why, Why::Twice { name: "U1".to_owned() });
    assert_eq!(refused.line, line_of(BOARD, "ref = \"R1\""));
    let refused = names("ref = \"J2\"", "ref = \"J1\"");
    assert_eq!(refused.why, Why::Twice { name: "J1".to_owned() });
    let refused = names("net = \"+VBUS\"", "net = \"GND\"");
    assert_eq!(refused.why, Why::Twice { name: "GND".to_owned() });
}

#[test]
fn a_board_is_turned_by_quarters_only() {
    let refused = names("hide =", "turn = 45\nhide =");
    assert_eq!((refused.why, refused.line), (Why::BadTurn, line_of(NAMES, "hide =")));
}

#[test]
fn numbers_that_no_board_has() {
    for (old, new) in [
        ("at = [20.0, 10.0]", "at = [nan, 10.0]"),
        ("at = [20.0, 10.0]", "at = [inf, 10.0]"),
        ("at = [20.0, 10.0]", "at = [2e9, 10.0]"),
        ("diameter = 3.2", "diameter = 0.0"),
        ("size = [1.0, 0.4]", "size = [-1.0, 0.4]"),
        ("rotation = 90.0", "rotation = nan"),
        ("body = [[-2.0, -1.0], [2.0, 1.0]]", "body = [[2.0, -1.0], [-2.0, 1.0]]"),
        ("diameter = 1.0", "diameter = inf"),
    ] {
        let refused = board(old, new);
        assert!(matches!(refused.why, Why::BadNumber { .. }), "{new}: {refused}");
        assert!(refused.line.is_some(), "{new} has no line");
    }
}

#[test]
fn a_shape_that_encloses_nothing() {
    let refused = board("[2.0, -3.0], [3.0, -3.0], [3.0, 3.0], [2.0, 3.0], [2.0, 2.0], [-3.0, 2.0]]", "[1.0, -2.0]]");
    assert_eq!(refused.why, Why::BadShape { what: "a body" });
    assert_eq!(refused.line, line_of(BOARD, "ref = \"J2\""));
    let flat = "format = 1\nboard = \"b\"\n[outline]\nstart = [0, 0]\nedges = [{ to = [9, 0] }, { to = [0, 0] }]";
    assert_eq!(read(flat, None).expect_err("a refusal").why, Why::BadShape { what: "the outline" });
}

#[test]
fn more_parts_than_a_board_has() {
    let mut many = BOARD.to_owned();
    for number in 0..10_000 {
        writeln!(many, "[[footprint]]\nref = \"C{number}\"\nat = [1.0, 1.0]").expect("a text");
    }
    let refused = read(&many, None).expect_err("a refusal");
    assert_eq!(refused.why, Why::TooMany { what: "parts", most: 10_000 });
}

#[test]
fn a_number_of_a_pin_that_is_a_text() {
    let refused = board("number = \"A4\"", &format!("number = \"{}\"", "A".repeat(65)));
    assert!(matches!(refused.why, Why::TooMany { most: 64, .. }), "{refused}");
    assert_eq!(refused.line, line_of(BOARD, "ref = \"J2\""));
}
