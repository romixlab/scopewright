//! Frames as defmt writes them, from the tests of defmt 1.2.0, `tests/encode.rs`: the comment names the test there.
//! Their text, and that of the display hints, is what defmt's book says (chapters `hints`, `format` and `bitfields`).

use crate::text;

/// The text of `values`, sent for the type at index 2.
fn part(types: &[&str], values: &[u8]) -> String {
    let mut entries = vec![("defmt_info", "{}")];
    entries.extend(types.iter().map(|ty| ("defmt_derived", *ty)));
    text(&entries, &[&[1, 0, 2, 0], values].concat())
}

/// The text of `values` in a message of `format`.
fn said(format: &str, values: &[u8]) -> String {
    text(&[("defmt_info", format)], &[&[1, 0], values].concat())
}

#[test]
fn text_a_type_writes_itself() {
    // debug_attr_struct: the text of `Debug` ends with 0xff
    let types = ["X {{ y: {=bool}, d: {=?} }}", "{=__internal_Debug}"];
    assert_eq!(part(&types, b"\0\x03\0DebugOnly { _a: 3 }\xff"), "X { y: false, d: DebugOnly { _a: 3 } }");
    // display_attr_enum
    let types = ["Bool({=bool})|Display({=?})", "{=__internal_Display}"];
    assert_eq!(part(&types, b"\x01\x03\0Display\xff"), "Display(Display)");
}

#[test]
fn a_list_of_types_that_write_themselves() {
    // slice_struct_manual_multiwrite: a list says its type once, each element the strings it writes
    let types = ["{=[?]}", "{=__internal_FormatSequence}", "y={=u8}", "z={=u16}"];
    let element = |y: u8, z: u8| [4, 0, y, 5, 0, z, 0, 0, 0];
    let list = [&[2, 0, 0, 0, 3, 0][..], &element(1, 2), &element(3, 4)].concat();
    assert_eq!(part(&types, &list), "[y=1z=2, y=3z=4]");
}

#[test]
fn enums_in_enums() {
    // nested_enum
    let types = [
        "Variant1 {{ pre: {=u8}, inner: {=?}, post: {=u8} }}|Variant2|Variant3({=?})",
        "A({=?}, {=u8})|_B",
        "A|B|C",
    ];
    assert_eq!(
        part(&types, &[0, 0xee, 3, 0, 0, 4, 0, 1, 7, 0xab]),
        "Variant1 { pre: 238, inner: A(B, 7), post: 171 }"
    );
    assert_eq!(part(&types, &[1]), "Variant2");
    // univariant_enum: the only variant is not sent
    assert_eq!(part(&["Variant({=u8}, {=u16})"], &[0x1f, 0xaa, 0xaa]), "Variant(31, 43690)");
}

#[test]
fn a_variant_past_255_takes_two_bytes() {
    // defmt-macros 1.2.0, src/derives/format/codegen/enum_data.rs, DiscriminantEncoder: one byte up to 255 variants
    let variants = |count: usize| (0..count).map(|variant| format!("V{variant}")).collect::<Vec<_>>().join("|");
    assert_eq!(part(&[&variants(255)], &[254]), "V254");
    assert_eq!(part(&[&variants(256)], &[255, 0]), "V255");
}

#[test]
fn a_bar_in_text_a_type_writes_is_no_variant() {
    // defmt-macros 1.2.0, src/function_like/write.rs: `write!` sends the index and the values only
    let entries = [
        ("defmt_info", "{}"),
        ("defmt_prim", "{=__internal_FormatSequence}"),
        ("defmt_write", "a|{=u8}"),
    ];
    assert_eq!(text(&entries, &[1, 0, 2, 0, 3, 0, 7, 0, 0]), "a|7");
}

#[test]
fn lists_of_numbers_and_flags() {
    // slice, slice_of_usize, slice_of_bools
    assert_eq!(part(&["{=[?]}", "{=u8}"], &[2, 0, 0, 0, 3, 0, 23, 42]), "[23, 42]");
    assert_eq!(part(&["{=[?]}", "{=usize}"], &[2, 0, 0, 0, 3, 0, 23, 0, 0, 0, 42, 0, 0, 0]), "[23, 42]");
    assert_eq!(part(&["{=[?]}", "{=bool}"], &[3, 0, 0, 0, 3, 0, 1, 1, 0]), "[true, true, false]");
    // an array sends no length: defmt 1.2.0, src/export/mod.rs, fmt_array
    assert_eq!(part(&["{=[?;3]}", "{=u8}"], &[3, 0, 1, 2, 3]), "[1, 2, 3]");
    assert_eq!(part(&["{=[?]}", "{=u8}"], &[0, 0, 0, 0, 3, 0]), "[]");
}

#[test]
fn primitives() {
    // format_primitives
    assert_eq!(part(&["{=f32}"], &[246, 40, 164, 64]), "5.13");
    assert_eq!(part(&["{=isize}"], &(-128_i32).to_le_bytes()), "-128");
    assert_eq!(said("{=f64}", &1.0_f64.to_le_bytes()), "1.0");
    assert_eq!(said("{=[u8;3]}", &[1, 2, 3]), "[1, 2, 3]");
    let interned = [("defmt_info", "{=istr}"), ("defmt_str", "100 {% of |")];
    assert_eq!(text(&interned, &[1, 0, 2, 0]), "100 {% of |");
}

#[test]
fn numbers_in_other_bases() {
    assert_eq!(said("{=u8:x} {=u8:X} {=u8:#x} {=u8:#04X}", &[42, 171, 42, 10]), "2a AB 0x2a 0x0A");
    assert_eq!(said("{=u8:o} {=u8:#o} {=u8:08b} {=u8:03}", &[8, 8, 5, 7]), "10 0o10 00000101 007");
    assert_eq!(said("{=i8:b} {=i8:03} {=i32}", &[0xff, 0xfb, 0xfe, 0xff, 0xff, 0xff]), "11111111 -05 -2");
}

#[test]
fn bytes_with_a_hint() {
    let bytes = |hint: &str, bytes: &[u8]| said(&format!("{{=[u8;{}]:{hint}}}", bytes.len()), bytes);
    assert_eq!(bytes("#04x", &[1, 255]), "[0x01, 0xff]");
    assert_eq!(bytes("a", b"a\"'\\\n\xff "), "b\"a\\\"'\\\\\\n\\xff \"");
    assert_eq!(said("{0=0..16:a}", &[0x69, 0x48]), "b\"Hi\"");
    assert_eq!(bytes("cbor", &[1, 2]), "[1, 2]", "a hint the app does not know changes nothing");
    assert_eq!(bytes("new", &[1, 2]), "[1, 2]");
}

#[test]
fn times() {
    let at = |hint: &str, time: u64| said(&format!("{{=u64:{hint}}}"), &time.to_le_bytes());
    assert_eq!(at("ms", 1_250), "1.250");
    assert_eq!(at("tus", 3_661_000_002), "01:01:01.000002");
    assert_eq!(at("tms", 90_061_003), "1:01:01:01.003");
    assert_eq!(at("ts", 59), "00:00:59");
    assert_eq!(at("iso8601ms", 0), "1970-01-01T00:00:00.000Z");
    assert_eq!(at("iso8601s", 951_782_400), "2000-02-29T00:00:00Z");
}

#[test]
fn flags_are_named() {
    // defmt-macros 1.2.0, src/items/bitflags.rs: the hint names the type, a symbol holds each flag
    let entries = [
        ("defmt_info", "{}"),
        ("defmt_bitflags", "{=u8:__internal_bitflags_Flags@fixture@0@fixture}"),
        ("defmt_bitflags_value", "Flags::1::B=2"),
        ("defmt_bitflags_value", "Flags::0::A=1"),
        ("defmt_bitflags_value", "Flags::2::AB=3"),
    ];
    assert_eq!(text(&entries, &[1, 0, 2, 0, 2]), "B");
    assert_eq!(text(&entries, &[1, 0, 2, 0, 3]), "A | B | AB");
    assert_eq!(text(&entries, &[1, 0, 2, 0, 0]), "(empty)");
    assert_eq!(text(&entries[..2], &[1, 0, 2, 0, 3]), "3", "a file without the flags gives the number");
}
