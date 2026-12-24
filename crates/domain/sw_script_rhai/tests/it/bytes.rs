//! The functions over bytes as a script calls them: their forms, their errors and their limits.

use crate::{printed, run, run_within};
use std::sync::Arc;
use sw_script::{FakeHost, Fault, FaultKind, Limits, Steps};
use ww_si::Count;

/// The one line that `print` of `value` gives.
#[track_caller]
fn shown(value: &str) -> String {
    printed(&format!("print({value});")).join("\n")
}

/// The error that ends `text`.
#[track_caller]
fn fault(text: &str) -> Fault {
    run(text, &Arc::new(FakeHost::default())).expect_err(text)
}

/// The kind of the error that ends `text` within `limits`.
#[track_caller]
fn ends(text: &str, limits: &Limits) -> FaultKind {
    run_within(text, &Arc::new(FakeHost::default()), limits).expect_err(text).kind
}

#[test]
fn a_loop_over_bytes_gives_integers() {
    let text = r#"for byte in from_hex("2441") { print(`${byte == 0x24} ${type_of(byte)} ${byte + 1}`); }"#;
    assert_eq!(printed(text), ["true i64 37", "false i64 66"], "each byte compares and adds as an integer");
}

#[test]
fn a_method_changes_the_buffer_in_place() {
    let text = r#"
        let rest = from_hex("610d0a620a6364002a");
        print(rest.take_lines());
        print(hex(rest));
        print(hex(rest.take(1)));
        print(hex(rest.take_until(0)));
        print(hex(rest));
    "#;
    assert_eq!(printed(text), [r#"["a", "b"]"#, "6364002a", "63", "6400", "2a"], "each cut leaves the rest");
}

#[test]
fn a_method_changes_a_buffer_inside_a_map() {
    let text = r#"
        let state = #{ rest: from_hex("610a62") };
        print(state.rest.take_lines());
        print(hex(state.rest));
    "#;
    assert_eq!(printed(text), [r#"["a"]"#, "62"], "as `this.rest` of a decoder");
}

#[test]
fn a_cut_that_is_not_there_gives_nothing_and_cuts_nothing() {
    let text = r#"
        let rest = from_hex("0102");
        print(rest.take(3) == ());
        print(rest.take_until(0x0A) == ());
        print(rest.take_lines().len());
        print(hex(rest));
    "#;
    assert_eq!(printed(text), ["true", "true", "0", "0102"], "the buffer keeps both bytes");
}

#[test]
fn a_cut_called_as_a_function_is_an_error_at_its_place() {
    for call in [
        "take_lines(rest)",
        "take(rest, 1)",
        "take_until(rest, 1)",
        "take_lines(state.rest)",
        "take(state.rest, 1)",
    ] {
        let found = fault(&format!("let rest = blob(4, 1);\nlet state = #{{ rest: blob(4, 1) }};\n{call};"));
        assert!(found.message.contains("rest.take"), "{call} says the right form: {found:?}");
        assert_eq!(found.at.map(|at| at.line), Some(3), "{call} says its line: {found:?}");
    }
}

#[test]
fn a_cut_of_a_constant_is_an_error() {
    let found = fault("const REST = blob(4, 10);\nREST.take_lines();");
    assert_eq!(found.kind, FaultKind::Script, "a constant does not change: {found:?}");
}

#[test]
fn a_wrong_argument_of_a_cut_is_an_error_at_its_place() {
    for (call, says) in [
        ("rest.take(-1)", "negative"),
        ("rest.take_until(256)", "256"),
        ("rest.take(\"1\")", "take"),
    ] {
        let found = fault(&format!("let rest = blob(4);\n{call};"));
        assert!(found.message.contains(says), "{call} says {says}: {found:?}");
        assert_eq!(found.at.map(|at| at.line), Some(2), "{call} says its line: {found:?}");
    }
}

#[test]
fn an_error_of_a_cut_can_be_caught() {
    let text = "let rest = blob(2, 7); try { rest.take(-1); } catch { print(hex(rest)); }";
    assert_eq!(printed(text), ["0707"], "the script goes on with its buffer");
}

#[test]
fn find_takes_bytes_a_text_and_a_byte() {
    let data = r#"from_hex("24414224")"#;
    for (call, place) in [
        (r#"find(from_hex("4142"))"#, "1"),
        (r#"find(from_hex("24"), 1)"#, "3"),
        (r#"find("AB")"#, "1"),
        (r#"find("$", 1)"#, "3"),
        ("find(0x24)", "0"),
        ("find(0x24, 1)", "3"),
        ("find(0x25)", "-1"),
        ("find(0x24, 99)", "-1"),
    ] {
        assert_eq!(shown(&format!("{data}.{call}")), place, "the place that {call} finds");
    }
    assert!(fault("blob(1).find(0, -1)").message.contains("outside"), "no place before the data");
    assert!(fault("blob(1).find(300)").message.contains("300"), "no byte");
}

#[test]
fn a_number_is_read_at_its_place() {
    let data = r#"from_hex("fffe0102030405060708")"#;
    for (call, number) in [
        ("u8(1)", "254"),
        ("i8(1)", "-2"),
        ("u16_le(0)", "65279"),
        ("u16_be(0)", "65534"),
        ("i16_le(0)", "-257"),
        ("i16_be(0)", "-2"),
        ("u32_le(2)", "67305985"),
        ("u32_be(2)", "16909060"),
        ("i32_le(0)", "33685247"),
        ("i32_be(0)", "-130814"),
        ("i64_le(2)", "578437695752307201"),
        ("i64_be(2)", "72623859790382856"),
        ("bits(0, 0, 9)", "255"),
        ("bits(2, 8, 4)", "2"),
    ] {
        assert_eq!(shown(&format!("{data}.{call}")), number, "what {call} reads");
    }
}

#[test]
fn a_float_is_read_at_its_place() {
    for (data, call) in [
        ("0000c03f", "f32_le(0)"),
        ("3fc00000", "f32_be(0)"),
        ("000000000000f83f", "f64_le(0)"),
        ("3ff8000000000000", "f64_be(0)"),
    ] {
        assert_eq!(shown(&format!("from_hex(\"{data}\").{call} == 1.5")), "true", "{call} reads 1.5");
    }
}

#[test]
fn a_number_outside_the_data_says_its_place_and_the_length() {
    for call in ["u8(3)", "u16_le(2)", "i32_be(0)", "f64_le(0)", "u8(-1)", "bits(2, 4, 5)"] {
        let found = fault(&format!("let data = blob(3);\ndata.{call};"));
        assert!(found.message.contains("outside the data, which has 3 bytes"), "{call} says the length: {found:?}");
        assert_eq!(found.at.map(|at| at.line), Some(2), "{call} says its line: {found:?}");
    }
}

#[test]
fn checksums_take_bytes_and_a_text() {
    for (name, sum) in [
        ("xor", "49"),
        ("sum8", "221"),
        ("crc8", "244"),
        ("crc16_modbus", "19255"),
        ("crc16_ccitt", "10673"),
        ("crc32", "3421780262"),
    ] {
        assert_eq!(shown(&format!(r#"{name}("123456789")"#)), sum, "{name} of a text");
        assert_eq!(shown(&format!(r#"{name}(from_hex("313233343536373839"))"#)), sum, "{name} of bytes");
    }
}

#[test]
fn any_other_crc_is_described_by_a_map() {
    let kermit = r#"crc("123456789", #{ width: 16, poly: 0x1021, reflect: true })"#;
    assert_eq!(shown(kermit), "8585", "CRC-16/KERMIT, 0x2189");
    let usb = r#"crc(from_hex("313233343536373839"), #{ width: 5, poly: 5, init: 31, reflect: true, xor_out: 31 })"#;
    assert_eq!(shown(usb), "25", "CRC-5/USB, 0x19");
}

#[test]
fn a_wrong_description_of_a_crc_says_what_is_wrong() {
    for (shape, says) in [
        ("poly: 7", "`width`"),
        ("width: 8", "`poly`"),
        ("width: 33, poly: 7", "33"),
        ("width: 8, poly: 256", "`poly`"),
        ("width: 8, poly: 7, reflect: 1", "`reflect`"),
        ("width: 8, poly: 7, refin: true", "xor_out"),
        ("width: \"8\", poly: 7", "`width`"),
    ] {
        let found = fault(&format!("crc(\"a\", #{{ {shape} }});"));
        assert!(found.message.contains(says), "{shape} says {says}: {found:?}");
    }
}

#[test]
fn a_frame_gives_its_data_or_nothing() {
    assert_eq!(shown(r#"hex(cobs_decode(from_hex("0311220233 00")))"#), "11220033", "COBS");
    assert_eq!(shown(r#"cobs_decode(from_hex("0511")) == ()"#), "true", "a broken COBS frame");
    assert_eq!(shown(r#"hex(slip_decode(from_hex("c001dbdcc0")))"#), "01c0", "SLIP");
    assert_eq!(shown(r#"slip_decode(from_hex("01db07")) == ()"#), "true", "a broken SLIP frame");
}

#[test]
fn bytes_become_text_and_come_back() {
    assert_eq!(shown(r#"text(from_hex("41ff42"))"#), r"A\xffB", "a bad byte is shown");
    assert_eq!(shown(r#"hex(from_hex("00 FF"))"#), "00ff", "small letters without spaces");
    assert_eq!(shown(r#"hex(from_hex(from_hex("00ff")))"#), "00ff", "bytes come back as they are");
    assert!(fault("from_hex(\"0g\")").message.contains("'g' at 1"), "it says which character");
}

#[test]
fn a_line_longer_than_a_text_is_told_and_stays() {
    let limits = Limits { text_max: Count::new(50), ..Limits::default() };
    let host = Arc::new(FakeHost::default());
    let text = "let rest = blob(60, 65);\nrest.push(10);\ntry { rest.take_lines(); } catch { print(rest.take_until(10).len()); }";
    run_within(text, &host, &limits).expect("the script cuts it off as bytes");
    assert_eq!(host.lines(), ["61"], "nothing of the line was lost");
}

#[test]
fn work_over_bytes_counts_as_steps() {
    let limits = Limits { steps_max: Steps::new(200_000), ..Limits::default() };
    // each loop alone is a few thousand steps; its bytes are millions
    for call in [
        "crc32(data)",
        "crc(data, #{ width: 8, poly: 7 })",
        "data.find(1)",
        "data.take_lines()",
        "data.take_until(1)",
        "hex(data)",
        "slip_decode(data)",
    ] {
        let text = format!("let data = blob(50_000); for round in 0..200 {{ {call}; }}");
        assert_eq!(ends(&text, &limits), FaultKind::Limit, "{call} counts its bytes");
        let caught = format!("let data = blob(50_000); loop {{ try {{ {call}; }} catch {{ }} }}");
        assert_eq!(ends(&caught, &limits), FaultKind::Limit, "{call} cannot be caught at its end");
    }
}

#[test]
fn a_search_counts_only_the_bytes_it_looks_at() {
    let limits = Limits { steps_max: Steps::new(10_000_000), ..Limits::default() };
    for (search, text) in [
        (
            "a byte at the front, cut",
            "let rest = blob(50_000); for frame in 0..5_000 { rest.take_until(0); } print(rest.len());",
        ),
        (
            "a byte at the front, found",
            "let rest = blob(50_000); for frame in 0..5_000 { rest.find(0); } print(rest.len() - 5_000);",
        ),
        (
            "a long run",
            "let wanted = blob(45_000); wanted.push(1); print(blob(90_000).find(wanted) + 45_001);",
        ),
    ] {
        let host = Arc::new(FakeHost::default());
        run_within(text, &host, &limits).unwrap_or_else(|fault| panic!("{search}: {fault:?}"));
        assert_eq!(host.lines(), ["45000"], "{search}");
    }
}

#[test]
fn no_call_panics_for_any_integers() {
    let edges = "[-9223372036854775807 - 1, -1, 0, 1, 7, 8, 63, 64, 255, 256, 9223372036854775807]";
    let calls = [
        "data.take(a)",
        "data.take_until(a)",
        "data.find(a, b)",
        "data.find(data, a)",
        "data.u8(a)",
        "data.i64_be(a)",
        "data.f64_le(a)",
        "data.bits(a, b, 1)",
        "data.bits(0, a, b)",
        "crc(data, #{ width: a, poly: b, init: a, xor_out: b })",
    ];
    let tries: String = calls.iter().map(|call| format!("let data = blob(9, 3); try {{ {call}; }} catch {{ }}\n")).collect();
    let text = format!("let edges = {edges};\nfor a in edges {{ for b in edges {{\n{tries}}} }}\nprint(\"done\");");
    assert_eq!(printed(&text), ["done"], "every call answers or gives an error the script catches");
}
