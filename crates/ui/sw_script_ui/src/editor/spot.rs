//! Where in a script's text something is wrong.

use crate::view::Fault;
use crate::words::{byte_of, index_of};
use egui::text::CharRange;
use std::ops::Range;
use sw_script_api::TextPlace;

/// Where a fault is in the text.
pub(super) struct Spot {
    /// The bytes of its line, with the end of the line.
    pub(super) line: Range<usize>,
    /// The characters that are underlined.
    pub(super) under: CharRange,
    pub(super) is_error: bool,
}

impl Spot {
    /// Where `fault` is in `text`: underlined from its place to the end of the word there, or its whole line when
    /// nothing stands at its place.
    pub(super) fn of(text: &str, fault: &Fault) -> Option<Self> {
        let at = fault.at?;
        let first = index_of(text, TextPlace { line: at.line, column: 1 })?;
        let start = byte_of(text, first);
        let rest = &text[start..];
        let length = rest.find('\n').unwrap_or(rest.len());
        let line = start..(start + length + 1).min(text.len());
        let letters = &rest[..length];
        let before = usize::try_from(at.column).ok()?.saturating_sub(1);
        let is_name = |c: &char| c.is_alphanumeric() || *c == '_';
        let long = letters.chars().skip(before).take_while(is_name).count();
        // a sign that is no part of a name is underlined alone
        let long = long.max(letters.chars().skip(before).take(1).count());
        let under = if long == 0 {
            first..first + letters.chars().count()
        } else {
            first + before..first + before + long
        };
        Some(Self { line, under, is_error: fault.is_error })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_underlines_the_word_at_its_place() {
        let text = "let é = 1;\nfoo(bar);";
        let fault = |line, column| Fault {
            at: Some(TextPlace { line, column }),
            message: String::new(),
            is_error: true,
        };
        let under = |fault: &Fault| {
            let letters = Spot::of(text, fault)?.under;
            Some(text.chars().skip(letters.start.0).take((letters.end - letters.start).0).collect::<String>())
        };
        assert_eq!(under(&fault(2, 5)).as_deref(), Some("bar"));
        assert_eq!(under(&fault(2, 4)).as_deref(), Some("("));
        // a place past the end of its line, as a check gives for a missing `;`
        assert_eq!(under(&fault(1, 99)).as_deref(), Some("let é = 1;"));
        assert_eq!(under(&fault(7, 1)), None);
    }
}
