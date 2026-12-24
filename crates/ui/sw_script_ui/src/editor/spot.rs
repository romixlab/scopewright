//! Where in a script's text something is wrong.

use crate::view::Fault;
use crate::words::{byte_of, index_of};
use std::ops::Range;
use sw_script_api::TextPlace;

/// Where a fault is in the text, in bytes.
pub(super) struct Spot {
    /// Its line, with the end of the line.
    pub(super) line: Range<usize>,
    /// What is underlined.
    pub(super) under: Range<usize>,
    pub(super) is_error: bool,
}

impl Spot {
    /// Where `fault` is in `text`: underlined from its place to the end of the word there, or its whole line when
    /// nothing stands at its place.
    pub(super) fn of(text: &str, fault: &Fault) -> Option<Self> {
        let at = fault.at?;
        let start = byte_of(text, index_of(text, TextPlace { line: at.line, column: 1 })?);
        let rest = &text[start..];
        let length = rest.find('\n').unwrap_or(rest.len());
        let line = start..(start + length + 1).min(text.len());
        let from = start + byte_of(&rest[..length], usize::try_from(at.column).ok()?.saturating_sub(1));
        let word = &text[from..start + length];
        let is_name = |c: char| c.is_alphanumeric() || c == '_';
        let long = word.find(|c: char| !is_name(c)).unwrap_or(word.len());
        let long = long.max(word.chars().next().map_or(0, char::len_utf8));
        let under = if long == 0 { start..start + length } else { from..from + long };
        Some(Self { line, under, is_error: fault.is_error })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_underlines_the_word_at_its_place() {
        let text = "let a = 1;\nfoo(bar);";
        let fault = |line, column| Fault {
            at: Some(TextPlace { line, column }),
            message: String::new(),
            is_error: true,
        };
        let under = |fault: &Fault| Spot::of(text, fault).map(|spot| &text[spot.under]);
        assert_eq!(under(&fault(2, 5)), Some("bar"));
        // a place past the end of its line, as a check gives for a missing `;`
        assert_eq!(under(&fault(1, 99)), Some("let a = 1;"));
        assert_eq!(under(&fault(7, 1)), None);
    }
}
