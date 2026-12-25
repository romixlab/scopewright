//! What the reader refuses, in sentences.

use super::settings::CsvSettingsOwned;
use eventfull_reader_module::tables::{JobErrorOwned, Place};
use eventfull_reader_module::{Refused, unfit};
use sw_import_csv::{ChoicePart, Contradiction, CsvError, Given, Quote};

/// Why the text cannot be read, with a way out where there is one.
pub(super) fn refused(error: &CsvError, quote: Quote) -> JobErrorOwned {
    let way_out = match error {
        CsvError::OpenQuote { .. } | CsvError::LineTooLong { .. } if quote != Quote::Off => {
            " Where a quote is a character like any other, choose no quotes."
        }
        _ => "",
    };
    unfit(Place::All, format!("{}{way_out}", sentence(&error.to_string())))
}

/// Why the look at the first bytes ended. A text that has nothing left under the lines given names the first of them.
pub(super) fn not_guessed(error: &CsvError, given: &Given) -> JobErrorOwned {
    let CsvError::Choices(why) = error else {
        return refused(error, given.quote.unwrap_or_default());
    };
    let field = if given.first.is_some() {
        "first"
    } else if given.head.is_guess() {
        "units"
    } else {
        "head"
    };
    Refused::of::<CsvSettingsOwned>(field, sentence(why)).into()
}

/// The setting that contradicts another.
pub(super) fn contradicts(contradiction: &Contradiction) -> JobErrorOwned {
    let field = match contradiction.part {
        ChoicePart::Decimal => "decimal",
        ChoicePart::Grouping => "grouping",
        ChoicePart::Comment => "comment",
        ChoicePart::Head => "head",
        ChoicePart::Units => "units",
        _ => "columns",
    };
    Refused::of::<CsvSettingsOwned>(field, sentence(&contradiction.why)).into()
}

/// `words` as a sentence: a capital at the start, a full stop at the end.
pub(super) fn sentence(words: &str) -> String {
    let mut chars = words.chars();
    let first = chars.next().into_iter().flat_map(char::to_uppercase);
    let mut sentence: String = first.chain(chars).collect();
    if !sentence.ends_with(['.', '!', '?']) {
        sentence.push('.');
    }
    sentence
}
