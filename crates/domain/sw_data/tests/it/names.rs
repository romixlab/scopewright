//! Names from outside: each is taken as it is or refused.

use sw_data::fixtures::{GOOD_NAMES, HOSTILE_NAMES};
use sw_data::names::{NAME_BYTES_MAX, NameError, check};

#[test]
fn a_name_that_leads_elsewhere_or_reads_as_another_is_refused() {
    for (name, why) in HOSTILE_NAMES {
        assert!(check(name).is_err(), "{name:?}: {why}");
    }
}

#[test]
fn a_name_in_any_script_is_kept_as_it_is() {
    for name in GOOD_NAMES {
        assert_eq!(check(name).map(|name| name.as_str()), Ok(*name));
    }
}

#[test]
fn a_name_has_at_most_255_bytes() {
    let longest = "\u{fc}".repeat(NAME_BYTES_MAX / 2) + "a";
    assert_eq!(longest.len(), NAME_BYTES_MAX);
    assert!(check(&longest).is_ok());
    assert_eq!(check(&(longest + "a")), Err(NameError::TooLong));
}

#[test]
fn a_refusal_says_what_is_wrong() {
    let told = |name| check(name).expect_err("refused").to_string();
    assert_eq!(told("a/b"), "the name holds '/', which separates the parts of a path");
    assert_eq!(told("a\u{202e}b"), "the name holds U+202E, which is not seen");
}
