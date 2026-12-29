//! Texts and numbers of a reader as the window shows them. A module and a file are strangers: what would not show is
//! written out, and what is too long is cut.

use core::ops::Range;
use eventfull_table_api::SENTENCE_MAX;

/// The most characters of a sentence shown. A reader that keeps to its contract has none longer, so none of its is cut.
const SENTENCE_SHOWN_MAX: usize = SENTENCE_MAX;
/// The numbers written without an exponent, by their size.
const PLAIN: Range<f64> = 1e-4..1e15;

/// `text` as the window shows a sentence from outside.
pub(super) fn sentence(text: &str) -> String {
    let mut chars = text.trim().chars();
    let head: String = chars.by_ref().take(SENTENCE_SHOWN_MAX).collect();
    let mut shown = sw_panels::shown(&head);
    if chars.next().is_some() {
        shown.push('…');
    }
    shown
}

/// `text` as [sentence], for a place where the window puts the full stop.
pub(super) fn clause(text: &str) -> String {
    sentence(text.trim().trim_end_matches('.'))
}

/// `value` as a person reads it.
pub(super) fn number(value: f64) -> String {
    if value == 0.0 || PLAIN.contains(&value.abs()) {
        value.to_string()
    } else {
        format!("{value:e}")
    }
}

/// `value` with `unit`, which comes from outside and may be empty.
pub(super) fn in_unit(value: &str, unit: &str) -> String {
    if unit.trim().is_empty() {
        value.to_owned()
    } else {
        format!("{value} {}", sw_panels::shown_name(unit))
    }
}

/// `many` things with their name: `1 row`, `401 rows`.
pub(super) fn counted(many: u64, name: &str) -> String {
    if many == 1 {
        format!("1 {name}")
    } else {
        format!("{many} {name}s")
    }
}

/// How long a list is, for [counted].
pub(super) fn length<T>(list: &[T]) -> u64 {
    many(list.len())
}

/// How many were counted, for [counted].
pub(super) fn many(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_is_cut_and_what_would_not_show_is_written_out() {
        assert_eq!(sentence(" a\u{202e}b\nc "), r"a\u{202e}b\u{a}c");
        let long = "x".repeat(SENTENCE_SHOWN_MAX);
        assert_eq!(sentence(&long), long);
        assert_eq!(sentence(&format!("{long}x")), format!("{long}…"));
        assert_eq!(clause("It ends."), "It ends");
    }

    #[test]
    fn a_number_is_short_whatever_its_size() {
        assert_eq!(number(0.0), "0");
        assert_eq!(number(-532.25), "-532.25");
        assert_eq!(number(1e300), "1e300");
        assert_eq!(number(1.5e-9), "1.5e-9");
        assert_eq!(in_unit("85", "°C"), "85 °C");
        assert_eq!(in_unit("85", ""), "85");
    }
}
