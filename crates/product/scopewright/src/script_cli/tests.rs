use super::{SCRIPT_TEXT_MAX, bounded, time};
use exact_units::Millis;
use std::io::Read as _;

#[test]
fn a_time_has_a_number_and_a_unit() {
    for (text, ms) in [
        ("500ms", 500),
        ("30s", 30_000),
        ("30 s", 30_000),
        ("5min", 300_000),
        ("2h", 7_200_000),
    ] {
        assert_eq!(time(text), Ok(Millis::new(ms)), "{text}");
    }
    for text in [
        "",
        "30",
        "s",
        "0s",
        "-1s",
        "1.5s",
        "3 days",
        "99999999999999999999s",
        "18446744073709551615h",
    ] {
        let error = time(text).expect_err(text);
        assert!(error.contains("such as 30s"), "{text}: {error}");
    }
}

#[test]
fn a_text_is_read_to_its_limit_and_no_further() {
    let longest = "a".repeat(SCRIPT_TEXT_MAX);
    assert_eq!(bounded(longest.as_bytes()).expect("as long as it may be"), longest);
    let error = bounded(std::io::repeat(b'a')).expect_err("it never ends");
    assert!(error.to_string().contains("48 KiB"), "{error}");
    let error = bounded([0xff_u8].as_slice().chain(&b"a"[..])).expect_err("no text");
    assert!(error.to_string().contains("UTF-8"), "{error}");
}
