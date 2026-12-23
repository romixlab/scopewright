//! Frames and format strings defmt would never write.

use crate::{firmware, text, why};
use sw_log::firmware::{Firmware, FirmwareError};
use sw_log::fixture::elf;
use sw_log::lines::{Level, What};

const MAX: [u8; 4] = u32::MAX.to_le_bytes();

#[test]
fn a_length_past_the_bytes_is_a_cut_frame() {
    for (format, length) in [("{=[u8]}", 4_u32), ("{=str}", u32::MAX), ("{=[?]}", u32::MAX)] {
        let entries = [("defmt_info", format), ("defmt_prim", "{=u8}")];
        let frame = [&[1, 0][..], &length.to_le_bytes(), &[2, 0, 1]].concat();
        assert_eq!(why(&entries, &frame), "the frame is cut", "{format}");
    }
    assert_eq!(why(&[("defmt_info", "{=__internal_Debug}")], b"\x01\0no end"), "the frame is cut");
    assert_eq!(why(&[("defmt_info", "{=[u8;18446744073709551615]}")], &[1, 0, 1]), "the frame is cut");
}

#[test]
fn a_list_of_types_without_bytes_ends_at_the_limit() {
    let entries = [("defmt_info", "{=[?]}"), ("defmt_derived", "Unit")];
    assert_eq!(text(&entries, &[1, 0, 2, 0, 0, 0, 2, 0]), "[Unit, Unit]");
    assert_eq!(why(&entries, &[&[1, 0][..], &MAX, &[2, 0]].concat()), "the frame is too large to show");
    let array = [("defmt_info", "{=[?;4000000000]}"), ("defmt_derived", "Unit")];
    assert_eq!(why(&array, &[1, 0, 2, 0]), "the frame is too large to show");
}

#[test]
fn types_lie_in_each_other_to_a_limit() {
    let entries = [("defmt_info", "{}"), ("defmt_derived", "End|Next({=?})")];
    let nested = |depth: usize| [&[1, 0][..], &[2, 0, 1].repeat(depth), &[2, 0, 0]].concat();
    assert_eq!(text(&entries, &nested(3)), "Next(Next(Next(End)))");
    assert_eq!(why(&entries, &nested(100_000)), "the frame is too large to show");
}

#[test]
fn a_long_text_is_not_shown() {
    let frame = [&[1, 0][..], &20_000_u32.to_le_bytes(), &vec![b'a'; 20_000]].concat();
    assert_eq!(why(&[("defmt_info", "{=str}")], &frame), "the frame is too large to show");
}

#[test]
fn values_that_are_none_of_their_type() {
    let broken = "a value in the frame is broken";
    for (format, value) in [
        ("{=bool}", &[2][..]),
        ("{=char}", &[0, 0xd8, 0, 0]),
        ("{=str}", &[1, 0, 0, 0, 0x80]),
        ("{=__internal_Display}", &[0x80, 0xff]),
        ("{=istr}", &[2, 0]),
        ("{=?}", &[1, 0]),
        ("{=?}", &[9, 0]),
        ("{=?}", &[2, 0, 7]),
    ] {
        let entries = [("defmt_info", format), ("defmt_derived", "A|B")];
        assert_eq!(why(&entries, &[&[1, 0], value].concat()), broken, "{format} {value:?}");
    }
    assert_eq!(
        why(&[("defmt_info", "a"), ("defmt_prim", "b")], &[2, 0]),
        "the firmware file does not know this frame"
    );
}

#[test]
fn a_format_string_nobody_knows_costs_only_its_own_frames() {
    let entries = [
        ("defmt_info", "{=new}"),
        ("defmt_info", "{4000000000=u8}"),
        ("defmt_info", "{=u8:0999999x}"),
        ("defmt_warn", "ok"),
    ];
    for index in 1..=3 {
        assert_eq!(why(&entries, &[index, 0, 1]), "the app does not know its format string");
    }
    assert_eq!(text(&entries, &[4, 0]), "ok");
}

#[test]
fn a_date_out_of_range_costs_only_its_own_frame() {
    let entries = [("defmt_info", "at {=u64:iso8601ms}"), ("defmt_warn", "next")];
    let frame = [&[1, 0][..], &u64::MAX.to_le_bytes(), &[2, 0]].concat();
    let date = What::Bytes {
        hex: "01 00 ff ff ff ff ff ff ff ff".to_owned(),
        why: Some("a time in the frame is out of range"),
    };
    let next = What::Message { level: Some(Level::Warn), text: "next".to_owned() };
    assert_eq!(firmware(&entries).read(&frame), [(None, date), (None, next)]);
}

#[test]
fn a_file_that_contradicts_itself_is_refused() {
    let refused = |encoding: &str, entries: &[(&str, &str)]| {
        let elf = elf(&[], encoding, entries).expect("the file is written");
        match Firmware::parse("app.elf", &elf) {
            Err(FirmwareError::Unreadable(error)) => error.to_string(),
            read => panic!("not refused: {read:?}"),
        }
    };
    let times = [("defmt_timestamp", "{=u8}"), ("defmt_timestamp", "{=u16}")];
    assert_eq!(refused("raw", &times), "it gives two formats for the time of a frame");
    assert_eq!(refused("morse", &[]), "it does not name one encoding of its frames that the app knows");
    let flag = refused("raw", &[("defmt_bitflags_value", "Flags::A=1")]);
    assert!(flag.starts_with("this symbol is not as defmt writes it"), "{flag}");
}
