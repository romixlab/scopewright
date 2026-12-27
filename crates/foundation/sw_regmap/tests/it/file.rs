//! Map files: written and read again, and each kind of mistake refused with its line.

use crate::fuzzed::check;
use std::path::Path;
use sw_regmap::file::{FILE_MAX, FileError, Why, parse, text};
use sw_regmap::{
    Access, AddressStep, AddressWidth, ByteOrder, CHECK_BYTES_MAX, ChipMap, ChipValue, DESCRIPTION_MAX, ExpectedByte, GROUPS_MAX, MAPS,
    MapError, MapFault, MapPlace, NAME_MAX, REGISTERS_MAX, RegisterWidth, STRETCHES_MAX, UNIT_MAX,
};

/// A file with every key but `register_address_bytes` and `step`, a seed of the fuzz target too.
const FILE: &str = include_str!("../../../../../fuzz/corpus/regmap_file/every_key");

/// The map of [FILE].
fn map() -> ChipMap {
    parse(FILE).expect("a map file")
}

/// Why [FILE] is refused once the first `old` in it is `new`.
fn refused(old: &str, new: &str) -> FileError {
    assert!(FILE.contains(old), "the file has no {old}");
    parse(&FILE.replacen(old, new, 1)).expect_err(new)
}

/// The line of [FILE] that holds the first `text`.
fn line_of(text: &str) -> Option<u32> {
    let at = FILE.lines().position(|line| line.contains(text))?;
    u32::try_from(at + 1).ok()
}

/// Asserts that [FILE] with `new` for `old` is refused on the line of `old`, with `why`.
#[track_caller]
fn assert_refused(old: &str, new: &str, why: Why) {
    let error = refused(old, new);
    assert_eq!((error.line, &error.why), (line_of(old), &why), "{new}: {error}");
}

/// The limit `fault` of the part `place`.
fn limit(place: MapPlace, fault: MapFault) -> Why {
    Why::Map(MapError { place, fault })
}

/// A file of nothing but `registers` registers, each of one byte at an address of its own.
fn file_of(registers: usize) -> String {
    let head = "format = \"scopewright-regmap\"\nversion = 1\nid = \"many\"\nchip = \"Many\"\nregister_address_bytes = 2\n";
    let register = |at| format!("[[register]]\naddress = \"0x{at:04X}\"\nname = \"R{at}\"\nbytes = 1\n");
    (0..registers).map(register).fold(head.to_owned(), |file, register| file + &register)
}

#[test]
fn a_file_says_all_a_map_holds() {
    let map = map();
    assert_eq!((&*map.id, &*map.chip, map.address), ("example-monitor", "Example Monitor", Some(0x40)));
    assert_eq!((map.register_address, map.step), (AddressWidth::One, AddressStep::Byte));
    let check = map.check.as_ref().expect("a check");
    assert_eq!((&check.ask[..], &check.from[..]), (&[0x3e, 0x01, 0x00][..], &[0xfe][..]));
    assert_eq!(check.expect, [ExpectedByte { mask: 0xff, value: 0x54 }, ExpectedByte { mask: 0xf0, value: 0x40 }]);
    assert_eq!(map.groups[0].stretches, [(0x02, 0x04), (0x07, 0x07)]);
    let names: Vec<&str> = map.registers.iter().map(|register| &*register.name).collect();
    assert_eq!(names, ["Configuration", "Voltage", "Limit"]);

    let configuration = &map.registers[0];
    assert_eq!((configuration.width, configuration.access), (RegisterWidth::Two, Access::ReadWrite));
    let bits: Vec<_> = configuration.fields().iter().map(|field| (field.high, field.low)).collect();
    assert_eq!(bits, [(15, 15), (2, 0)]);
    assert_eq!(configuration.fields()[1].values, ["power-down", "once", "again and again"]);

    let voltage = &map.registers[1];
    assert_eq!((voltage.width, voltage.order), (RegisterWidth::Three, ByteOrder::HighFirst));
    assert_eq!(voltage.text(8), "0.050 V", "8 × 125 / 100 + 40");
    assert_eq!(map.registers[2].order, ByteOrder::LowFirst, "the order of the whole map");
}

#[test]
fn a_file_read_and_written_again_is_the_same() {
    let written = text(&map()).expect("within the limits");
    assert_eq!(parse(&written), Ok(map()));
    assert_eq!(text(&parse(&written).expect("its own text")), Ok(written));
}

#[test]
fn every_map_of_the_app_goes_through_a_file_unchanged() {
    for &fixed in MAPS {
        let map = ChipMap::from(fixed);
        let written = text(&map).expect("within the limits");
        assert_eq!(parse(&written), Ok(map), "{}", fixed.id);
    }
}

#[test]
fn what_differs_from_most_chips_is_kept() {
    let mut map = map();
    (map.register_address, map.step) = (AddressWidth::Two, AddressStep::Register);
    map.registers[2].address = 0x1234;
    map.registers[2].width = RegisterWidth::Four;
    map.registers[0].order = ByteOrder::HighFirst;
    (map.address, map.check) = (None, None);
    map.chip = "a \"chip\"\nof two lines \\ °C".into();
    let written = text(&map).expect("within the limits");
    assert!(written.contains("0x1234"), "{written}");
    assert_eq!(parse(&written), Ok(map));
}

#[test]
fn numbers_are_written_as_in_a_datasheet() {
    let written = text(&map()).expect("within the limits");
    for part in [
        "address = \"0x40\"",
        "addresses = [\"0x02-0x04\", \"0x07\"]",
        "ask = \"3E 01 00\"",
        "mask = \"FF F0\"",
        "bits = \"15\"",
        "bits = \"2:0\"",
        "access = \"read-write\"",
    ] {
        assert!(written.contains(part), "no {part} in {written}");
    }
    assert!(
        !written.contains("plus = 0") && !written.contains("divide = 1\n"),
        "what changes nothing: {written}"
    );
}

#[test]
fn a_wrong_key_or_kind_is_refused_with_its_line() {
    for (old, new, part) in [
        ("decimals = 3", "decimal = 3", "decimal"),
        ("name = \"RST\"", "names = \"RST\"", "names"),
        ("from = \"FE\"", "form = \"FE\"", "form"),
        ("chip = \"Example Monitor\"", "chips = \"Example Monitor\"", "chips"),
        ("times = 125", "times = 1.25", "1.25"),
        ("times = 125", "times = 3000000000", "3000000000"),
        ("divide = 100", "divide = -1", "-1"),
        ("access = \"read-write\"", "access = \"write\"", "write"),
        ("order = \"high-first\"", "order = \"big\"", "big"),
        ("bytes = 3", "bytes = 3\nbytes = 2", "duplicate"),
        ("signed = true", "signed = ", ""),
    ] {
        let error = refused(old, new);
        let Why::Toml(why) = &error.why else {
            panic!("{new}: {error}");
        };
        assert!(why.message().contains(part), "{new}: {error}");
        let line = line_of(old).map(|line| if part == "duplicate" { line + 1 } else { line });
        assert_eq!(error.line, line, "{new}: {error}");
        assert!(error.to_string().starts_with("line "), "{error}");
    }
}

#[test]
fn a_missing_key_is_refused_with_the_line_of_its_register() {
    let error = refused("bytes = 2\n", "");
    assert!(error.to_string().contains("bytes"), "{error}");
    assert_eq!(error.line, line_of("[[register]]"));
}

#[test]
fn a_number_that_is_written_wrong_is_refused_with_its_line() {
    for address in ["40", "0x", "0x12345", "0x+4", "0x4G", "-1"] {
        assert_refused("address = \"0x00\"", &format!("address = \"{address}\""), Why::Address(address.to_owned()));
    }
    for bits in ["", "0:2", "2-0", "2:", "+2", "300"] {
        assert_refused("bits = \"2:0\"", &format!("bits = \"{bits}\""), Why::Bits(bits.to_owned()));
    }
    for bytes in ["3E0100", "3", "0x3E", "3E +1", "3E GG"] {
        assert_refused("ask = \"3E 01 00\"", &format!("ask = \"{bytes}\""), Why::Bytes(bytes.to_owned()));
    }
    assert_refused("\"0x02-0x04\"", "\"0x02:0x04\"", Why::Address("0x02:0x04".to_owned()));
    assert_refused("\"0x02-0x04\"", "\"0x04-0x02\"", limit(MapPlace::Group(0), MapFault::Address));
    for bytes in [0, 5] {
        assert_refused("bytes = 3", &format!("bytes = {bytes}"), Why::Width { most: 4 });
    }
    assert_refused("order = \"low-first\"", "register_address_bytes = 3", Why::Width { most: 2 });
}

#[test]
fn a_long_wrong_text_is_cut_in_its_error() {
    let Why::Address(told) = refused("address = \"0x00\"", &format!("address = \"{}\"", "ä".repeat(1_000))).why else {
        panic!("it is no address");
    };
    assert_eq!(told, "ä".repeat(32));
}

#[test]
fn registers_out_of_order_or_on_each_other_are_refused_with_their_line() {
    let second = limit(MapPlace::Register(1), MapFault::Overlap);
    assert_refused("address = \"0x02\"", "address = \"0x01\"", second.clone());
    assert_refused("address = \"0x02\"", "address = \"0x00\"", second);
    assert_refused("address = \"0x07\"", "address = \"0x04\"", limit(MapPlace::Register(2), MapFault::Overlap));
    assert_refused("address = \"0x07\"", "address = \"0x107\"", limit(MapPlace::Register(2), MapFault::Address));
}

#[test]
fn fields_on_each_other_or_outside_are_refused_with_their_line() {
    assert_refused("bits = \"2:0\"", "bits = \"15:0\"", limit(MapPlace::Field(0, 1), MapFault::Bits));
    assert_refused("bits = \"15\"", "bits = \"16\"", limit(MapPlace::Field(0, 0), MapFault::Bits));
    // the second field then stands above the first
    let error = refused("bits = \"15\"", "bits = \"1\"");
    assert_eq!((error.line, error.why), (line_of("bits = \"2:0\""), limit(MapPlace::Field(0, 1), MapFault::Bits)));
}

#[test]
fn a_name_used_twice_is_refused_with_its_line() {
    assert_refused("name = \"Voltage\"", "name = \"Configuration\"", limit(MapPlace::Register(1), MapFault::SameName));
    assert_refused("name = \"Settings\"", "name = \"Measured\"", Why::GroupTwice);
}

#[test]
fn an_empty_or_long_text_is_refused_with_its_line() {
    let long = |key: &str, most: usize| format!("{key} = \"{}\"", "x".repeat(most + 1));
    let (map, voltage, reset) = (MapPlace::Map, MapPlace::Register(1), MapPlace::Field(0, 0));
    assert_refused("id = \"example-monitor\"", "id = \"\"", limit(map, MapFault::NoName));
    assert_refused("chip = \"Example Monitor\"", &long("chip", NAME_MAX), limit(map, MapFault::TooLong));
    assert_refused("name = \"Measured\"", "name = \"\"", limit(MapPlace::Group(0), MapFault::NoName));
    assert_refused("name = \"Voltage\"", "name = \"\"", limit(voltage, MapFault::NoName));
    assert_refused("unit = \"V\"", &long("unit", UNIT_MAX), limit(voltage, MapFault::TooLong));
    let description = "description = \"Resets the chip.\"";
    assert_refused(description, &long("description", DESCRIPTION_MAX), limit(reset, MapFault::TooLong));
    let mode = MapPlace::Field(0, 1);
    assert_refused("\"once\"", "\"\"", limit(mode, MapFault::NoName));
    assert_refused("\"once\"", &format!("\"{}\"", "x".repeat(NAME_MAX + 1)), limit(mode, MapFault::TooLong));
}

#[test]
fn a_value_outside_its_limit_is_refused_with_its_line() {
    let voltage = MapPlace::Register(1);
    assert_refused("address = \"0x40\"", "address = \"0x80\"", limit(MapPlace::Map, MapFault::Address));
    assert_refused("address = \"0x40\"", "address = \"0x140\"", limit(MapPlace::Map, MapFault::Address));
    assert_refused("divide = 100", "divide = 0", limit(voltage, MapFault::DivideByZero));
    assert_refused("decimals = 3", "decimals = 10", limit(voltage, MapFault::Decimals));
    let values = format!("values = [{}]", "\"a\", ".repeat(9));
    assert_refused(
        "values = [\"power-down\", \"once\", \"again and again\"]",
        &values,
        limit(MapPlace::Field(0, 1), MapFault::Count),
    );
    let stretches = format!("addresses = [{}]", "\"0x02\", ".repeat(STRETCHES_MAX + 1));
    assert_refused("addresses = [\"0x02-0x04\", \"0x07\"]", &stretches, limit(MapPlace::Group(0), MapFault::Count));
}

#[test]
fn a_check_that_cannot_be_met_is_refused_with_its_line() {
    let long = "00 ".repeat(CHECK_BYTES_MAX + 1);
    for old in ["ask = \"3E 01 00\"", "from = \"FE\""] {
        let (key, _value) = old.split_once(' ').expect("a key");
        assert_refused(old, &format!("{key} = \"{long}\""), limit(MapPlace::Check, MapFault::Count));
    }
    assert_refused("mask = \"FF F0\"", "mask = \"FF\"", Why::Mask);
    assert_refused("mask = \"FF F0\"", "mask = \"FF 0F\"", limit(MapPlace::Check, MapFault::Bits));
    let nothing = "expect = \"54 40\"\nmask = \"FF F0\"";
    let error = refused(nothing, "expect = \"\"");
    assert_eq!((error.line, error.why), (line_of("expect ="), limit(MapPlace::Check, MapFault::Count)));
}

#[test]
fn a_register_is_a_number_or_bits() {
    let error = refused("access = \"read-write\"", "access = \"read-write\"\nunit = \"V\"");
    assert_eq!((error.line, error.why), (line_of("access =").map(|line| line + 1), Why::NumberAndFields));
    assert!(matches!(map().registers[1].value, ChipValue::Number(_)));
}

#[test]
fn another_format_or_version_is_refused_for_that() {
    let newer = Why::Format { format: "scopewright-regmap".to_owned(), version: 2 };
    assert_refused("version = 1", "version = 2", newer);
    let other = Why::Format { format: "scopewright-i2c-bus".to_owned(), version: 1 };
    assert_refused("scopewright-regmap", "scopewright-i2c-bus", other);
    let error = parse("format = \"scopewright-regmap\"\nversion = 2\n[new]\nkey = 1").expect_err("a newer file");
    assert!(matches!(error.why, Why::Format { version: 2, .. }), "not for the key it does not know: {error}");
    assert!(matches!(parse("").expect_err("nothing").why, Why::Toml(_)));
}

#[test]
fn more_than_a_map_holds_is_refused() {
    parse(&file_of(REGISTERS_MAX)).expect("the most registers");
    let error = parse(&file_of(REGISTERS_MAX + 1)).expect_err("one too many");
    let head = 5;
    let line = u32::try_from(head + REGISTERS_MAX * 4 + 1).ok();
    assert_eq!((error.line, error.why), (line, limit(MapPlace::Map, MapFault::Count)));
    assert_eq!(parse(&file_of(0)), Err(FileError { line: None, why: limit(MapPlace::Map, MapFault::Count) }));

    let groups = |count: usize| (0..count).map(|at| format!("[[group]]\nname = \"G{at}\"\naddresses = [\"0x00\"]\n"));
    let with_groups = |count| groups(count).fold(file_of(1), |file, group| file + &group);
    parse(&with_groups(GROUPS_MAX)).expect("the most groups");
    let error = parse(&with_groups(GROUPS_MAX + 1)).expect_err("one too many");
    let line = u32::try_from(head + 4 + GROUPS_MAX * 3 + 1).ok();
    assert_eq!((error.line, error.why), (line, limit(MapPlace::Map, MapFault::Count)));
}

#[test]
fn a_file_longer_than_a_file_may_be_is_neither_read_nor_written() {
    let too_long = FileError { line: None, why: Why::TooLong };
    let filled = |len: usize| format!("{FILE}#{}", "x".repeat(len - FILE.len() - 1));
    assert_eq!(parse(&filled(FILE_MAX)), Ok(map()));
    assert_eq!(parse(&filled(FILE_MAX + 1)), Err(too_long.clone()));
    let mut map = parse(&file_of(REGISTERS_MAX)).expect("the most registers");
    for register in &mut map.registers {
        register.description = "x".repeat(DESCRIPTION_MAX).into();
    }
    assert_eq!(text(&map), Err(too_long));
}

#[test]
fn a_map_outside_its_limits_is_not_written() {
    let mut twice = map();
    twice.groups[1].name = twice.groups[0].name.clone();
    assert_eq!(text(&twice), Err(FileError { line: None, why: Why::GroupTwice }));
    let mut empty = map();
    empty.registers.clear();
    assert_eq!(text(&empty), Err(FileError { line: None, why: limit(MapPlace::Map, MapFault::Count) }));
}

#[test]
fn an_error_reads_as_one_sentence_with_its_line() {
    let line = line_of("address = \"0x02\"").expect("a register");
    assert_eq!(
        refused("address = \"0x02\"", "address = \"2\"").to_string(),
        format!("line {line}: \"2\" is no address: write it in hex, as 0x1A")
    );
    assert_eq!(
        refused("address = \"0x02\"", "address = \"0x01\"").to_string(),
        format!("line {line}: register 2: it overlaps the register before it, or stands before it")
    );
    assert!(!refused("decimals = 3", "decimal = 3").to_string().contains('\n'));
}

#[test]
fn the_corpus_of_regmap_file_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/regmap_file");
    let mut maps = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        maps += usize::from(check(&std::fs::read(&path).expect("a file of the corpus")).is_some());
    }
    assert!(maps >= 3, "{maps} maps in {}", folder.display());
}
