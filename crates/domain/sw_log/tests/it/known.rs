//! Frames and their text from the tests of defmt-decoder 1.2.0, `src/lib.rs`: the comment names the test there.
//!
//! Its frames have index 0 and the time `2`; here the first entry has index 1.

use crate::{firmware, text};
use sw_log::lines::{Level, What};

/// The message of `values` behind the index and the time of a frame of `format`.
fn said(format: &str, values: &[u8]) -> String {
    text(&[("defmt_info", format), ("defmt_timestamp", "{=u8:us}")], &[&[1, 0, 2], values].concat())
}

#[test]
fn numbers() {
    // all_integers
    let format = "Hello, {=u8} {=u16} {=u32} {=u64} {=u128} {=i8} {=i16} {=i32} {=i64} {=i128}!";
    let mut values = vec![42];
    values.extend(0xffff_u16.to_le_bytes());
    values.extend([0xff; 4 + 8 + 16 + 1 + 2 + 4 + 8 + 16]);
    let max = "Hello, 42 65535 4294967295 18446744073709551615 340282366920938463463374607431768211455 -1 -1 -1 -1 -1!";
    assert_eq!(said(format, &values), max);
    // indices
    assert_eq!(said("The answer is {0=u8} {0=u8}!", &[42]), "The answer is 42 42!");
    assert_eq!(said("The answer is {1=u16} {0=u8} {1=u16}!", &[42, 0xff, 0xff]), "The answer is 65535 42 65535!");
    // display_i16_with_hex_hint
    assert_eq!(said("i16 as hex {=i16:#x}", &[0xff, 0xff]), "i16 as hex 0xffff");
    // bools_simple
    assert_eq!(said("my bool={=bool}", &[1]), "my bool=true");
}

#[test]
fn time_and_level() {
    // display, display_iso8601_timestamp
    let entries = [("defmt_info", "at {=u64:iso8601ms}"), ("defmt_timestamp", "{=u8:us}")];
    let frame = [&[1, 0, 2][..], &1_618_910_624_804_u64.to_le_bytes()].concat();
    let message = What::Message {
        level: Some(Level::Info),
        text: "at 2021-04-20T09:23:44.804Z".to_owned(),
    };
    assert_eq!(firmware(&entries).read(&frame), [(Some("0.000002".to_owned()), message)]);
}

#[test]
fn nested_types() {
    // display_message
    let foo = [("defmt_info", "x={=?}"), ("defmt_derived", "Foo {{ x: {=u8} }}")];
    assert_eq!(text(&foo, &[1, 0, 2, 0, 42]), "x=Foo { x: 42 }");
    // format_sequence
    let sequence = [
        ("defmt_info", "{=__internal_FormatSequence}"),
        ("defmt_derived", "Foo"),
        ("defmt_derived", "Bar({=u8})"),
        ("defmt_derived", "State {=u8}|"),
    ];
    assert_eq!(text(&sequence, &[1, 0, 2, 0, 3, 0, 42, 4, 0, 0, 23, 0, 0]), "FooBar(42)State 23");
    // option
    let option = [
        ("defmt_info", "x={=?}"),
        ("defmt_derived", "None|Some({=?})"),
        ("defmt_derived", "{=u8}"),
    ];
    assert_eq!(text(&option, &[1, 0, 2, 0, 1, 3, 0, 42]), "x=Some(42)");
    assert_eq!(text(&option, &[1, 0, 2, 0, 0]), "x=None");
}

#[test]
fn hints_of_places_in_places() {
    let shown = |outer, inner, values: &[u8]| {
        let entries = [("defmt_info", outer), ("defmt_derived", inner)];
        text(&entries, &[&[1, 0, 2, 0], values].concat())
    };
    // display_use_inner_type_hint
    assert_eq!(shown("x={:b}", "S {{ x: {=u8:x} }}", &[42]), "x=S { x: 2a }");
    // display_use_outer_type_hint
    assert_eq!(shown("x={:b}", "S {{ x: {=u8:?} }}", &[42]), "x=S { x: 101010 }");
    // display_inner_str_in_struct
    assert_eq!(shown("{}", "S {{ x: {=str:?} }}", b"\x05\0\0\0Hello"), "S { x: \"Hello\" }");
}

#[test]
fn a_list_of_types() {
    // display_u8_vec
    let entries = [
        ("defmt_prim", "{=u8}"),
        ("defmt_prim", "{=[?]}"),
        ("defmt_derived", "Data {{ name: {=?:?} }}"),
        ("defmt_info", "{=[?]:a}"),
    ];
    let frame = [4, 0, 1, 0, 0, 0, 3, 0, 2, 0, 2, 0, 0, 0, 1, 0, 72, 105];
    assert_eq!(text(&entries, &frame), "[Data { name: b\"Hi\" }]");
}

#[test]
fn bit_fields() {
    // bitfields, _reverse_order, _different_indices, _u16, _mixed_types, _mixed
    assert_eq!(said("x: {0=0..4:b}, y: {0=3..8:#b}", &[0b1110_0101]), "x: 101, y: 0b11100");
    assert_eq!(said("x: {0=0..7:b}, y: {0=3..5:b}", &[0b1101_0010]), "x: 1010010, y: 10");
    assert_eq!(said("#0: {0=0..5:b}, #1: {1=3..8:b}", &[0b1111_0000, 0b1110_0101]), "#0: 10000, #1: 11100");
    let word = [0b1111_0000, 0b1110_0101];
    assert_eq!(said("x: {0=7..12:b}", &word), "x: 1011");
    assert_eq!(said("#0: {0=7..12:b}, #1: {1=0..5:b}", &[word[0], word[1], 0b1111_0001]), "#0: 1011, #1: 10001");
    let mixed = "#0: {0=7..12:b}, #1: {1=u8}, #2: {2=0..5:b}";
    assert_eq!(said(mixed, &[word[0], word[1], 42, 0b1111_0001]), "#0: 1011, #1: 42, #2: 10001");
}

#[test]
fn bit_fields_sent_without_the_bytes_around_them() {
    // bitfields_across_boundaries, _diff_indices, _truncated_front, _non_truncated_u32, _u128
    let word = [0b1101_0010, 0b0110_0011];
    assert_eq!(said("bitfields {0=0..7:b} {0=9..14:b}", &word), "bitfields 1010010 10001");
    let more = "bitfields {0=0..7:b} {0=9..14:b} {1=8..10:b}";
    assert_eq!(said(more, &[word[0], word[1], 0xff]), "bitfields 1010010 10001 11");
    assert_eq!(said("bitfields {0=9..14:b}", &[0b0110_0011]), "bitfields 10001");
    let long = [0b0110_0011, 0b0000_1111, 0b0101_1010, 0b1100_0011];
    assert_eq!(said("bitfields {0=0..2:b} {0=28..31:b}", &long), "bitfields 11 100");
    assert_eq!(said("x: {0=119..124:b}", &[0b1110_0101, 0b1110_0101]), "x: 1011");
}

#[test]
fn bytes_and_text() {
    // slice_with_trailing_args, string_with_trailing_data, char_data
    assert_eq!(said("x={=[u8]} trailing arg={=u8}", &[2, 0, 0, 0, 23, 42, 1]), "x=[23, 42] trailing arg=1");
    assert_eq!(said("Hello {=str} {=u8}", b"\x05\0\0\0World\x7d"), "Hello World 125");
    let chars = [0x61, 0, 0, 0, 0x9c, 0xf4, 1, 0];
    assert_eq!(said("Supports ASCII {=char} and Unicode {=char}", &chars), "Supports ASCII a and Unicode \u{1f49c}");
}
