//! What a step says: sentences, numbers in words, and findings that are finite.

use core::fmt::Display;
use eventfull_step_module::api::FigureOwned;
use eventfull_step_module::tables::{Measure, NAME_MAX, NoteLevel, NoteOwned, Place};

/// Why a choice this version does not know is refused.
pub(crate) const UNKNOWN: &str = "This version does not know the choice.";

/// `text` as a sentence: its first letter a capital, a full stop at its end.
pub(crate) fn sentence(text: impl Display) -> String {
    let text = text.to_string();
    let mut chars = text.chars();
    let first = chars.next().map(char::to_uppercase).into_iter().flatten();
    first.chain(chars).chain(['.']).collect()
}

/// `value` with six digits at most, as a person writes it: `1580.25`, `3.2e-9`.
pub(crate) fn digits(value: f64) -> String {
    let short = format!("{value:.5e}").parse().unwrap_or(value);
    if short == 0.0 || (1e-4..1e7).contains(&short.abs()) {
        format!("{short}")
    } else {
        format!("{short:e}")
    }
}

/// `value` with its unit, where it has one.
pub(crate) fn with_unit(value: f64, unit: &str) -> String {
    format!("{} {unit}", digits(value)).trim_end().to_owned()
}

/// So many of something: `1 spike`, `3 spikes`.
pub(crate) fn many(has: usize, what: &str) -> String {
    format!("{has} {what}{}", if has == 1 { "" } else { "s" })
}

/// `text`, at most `most` bytes of it.
pub(crate) fn cut(text: &str, most: usize) -> &str {
    text.get(..text.floor_char_boundary(most)).unwrap_or(text)
}

/// The name of a column made from the one called `of`: `Counts baseline`.
pub(crate) fn named(of: &str, what: &str) -> String {
    let room = NAME_MAX.saturating_sub(what.len() + 1);
    format!("{} {what}", cut(of, room).trim_end())
}

/// A note worth knowing, about all of the result.
pub(crate) fn told(text: impl Into<String>) -> NoteOwned {
    NoteOwned { level: NoteLevel::Told, place: Place::All, text: text.into() }
}

/// A note that says to look before the numbers are relied on.
pub(crate) fn doubtful(text: impl Into<String>) -> NoteOwned {
    NoteOwned { level: NoteLevel::Doubtful, ..told(text) }
}

/// A number with its error; None for one that is not finite. An error that is no number is left out.
pub(crate) fn measure(value: f64, error: Option<f64>) -> Option<Measure> {
    let error = error.filter(|error| error.is_finite() && *error >= 0.0);
    value.is_finite().then_some(Measure { value, error })
}

/// A number with a name, cut where a long unit makes it too long; None for one that is not finite.
pub(crate) fn figure(name: impl Into<String>, unit: &str, place: Place, number: Option<Measure>) -> Option<FigureOwned> {
    Some(FigureOwned {
        name: cut(&name.into(), NAME_MAX).to_owned(),
        unit: unit.to_owned(),
        place,
        number: number?,
    })
}

#[cfg(test)]
mod tests {
    use super::{cut, digits, measure, named, sentence, with_unit};

    #[test]
    fn numbers_are_written_short() {
        for (value, text) in [
            (0.0, "0"),
            (2.0, "2"),
            (1580.25, "1580.25"),
            (1.0 / 3.0, "0.333333"),
            (3.2e-9, "3.2e-9"),
            (-4e12, "-4e12"),
        ] {
            assert_eq!(digits(value), text);
        }
        assert_eq!((with_unit(2.5, "V"), with_unit(2.5, "")), ("2.5 V".to_owned(), "2.5".to_owned()));
    }

    #[test]
    fn a_name_keeps_what_was_added() {
        let long = named(&"µ".repeat(200), "baseline");
        assert!(long.len() <= 255 && long.ends_with("µ baseline"), "{long}");
        assert_eq!(cut("µµ", 3), "µ");
        assert_eq!(sentence("x does not rise"), "X does not rise.");
    }

    #[test]
    fn a_number_that_is_none_is_no_finding() {
        assert_eq!(measure(f64::INFINITY, None), None);
        assert_eq!(measure(1.0, Some(f64::NAN)).and_then(|m| m.error), None);
        assert_eq!(measure(1.0, Some(0.5)).and_then(|m| m.error), Some(0.5));
    }
}
