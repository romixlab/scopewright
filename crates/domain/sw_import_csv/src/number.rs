//! A cell's text as a number.

use crate::{Decimal, Dialect};

/// What stands for no value in a column of numbers or dates, in any case of its letters.
const MISSING: [&str; 6] = ["", "-", "nan", "na", "n/a", "null"];

/// Whether `text` says that there is no value.
pub(crate) fn is_missing(text: &str) -> bool {
    let text = text.trim();
    MISSING.iter().any(|word| text.eq_ignore_ascii_case(word))
}

/// `text` with a point before its decimals and nothing between its thousands; None where the digits before the
/// decimals are grouped other than by three, or where a character is in no number.
pub(crate) fn plain(text: &str, dialect: &Dialect) -> Option<String> {
    let text = text.trim();
    let mark = dialect.decimal.char();
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let whole = unsigned.find(|c: char| c == mark || c.is_ascii_alphabetic()).unwrap_or(unsigned.len());
    let (whole, rest) = unsigned.split_at_checked(whole)?;
    let mut plain = String::with_capacity(text.len());
    if text.starts_with('-') {
        plain.push('-');
    }
    match dialect.grouping.filter(|group| whole.contains(*group)) {
        Some(group) => {
            let mut groups = whole.split(group);
            let first = groups.next().filter(|first| (1..=3).contains(&first.len()) && !first.starts_with('0'))?;
            plain.push_str(first);
            for three in groups {
                plain.push_str(Some(three).filter(|three| three.len() == 3)?);
            }
        }
        None => plain.push_str(whole),
    }
    // what stands before the decimals is digits alone
    if plain.trim_start_matches('-').contains(|c: char| !c.is_ascii_digit()) {
        return None;
    }
    for c in rest.chars() {
        match c {
            c if c == mark => plain.push('.'),
            // also "inf", which a float reads as well
            c if c.is_ascii_alphanumeric() || matches!(c, '+' | '-') => plain.push(c),
            _ => return None,
        }
    }
    Some(plain)
}

/// The number `text` is written as; None where it is none, or has digits and is beyond what a 64-bit float holds.
pub(crate) fn number(text: &str, dialect: &Dialect) -> Option<f64> {
    let plain = plain(text, dialect)?;
    let number: f64 = plain.parse().ok()?;
    let beyond = number.is_infinite() && plain.contains(|c: char| c.is_ascii_digit());
    (!beyond).then_some(number)
}

impl Decimal {
    /// Its character.
    pub(crate) fn char(self) -> char {
        match self {
            Self::Point => '.',
            Self::Comma => ',',
        }
    }
}
