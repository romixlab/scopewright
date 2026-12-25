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
    let whole = match dialect.grouping.filter(|group| whole.contains(*group)) {
        Some(group) => ungrouped(whole, group)?,
        None => whole.to_owned(),
    };
    // behind it also an exponent, and "inf", which a float reads as well
    let fits = |c: char| c == mark || c.is_ascii_alphanumeric() || matches!(c, '+' | '-');
    let digits = whole.bytes().all(|b| b.is_ascii_digit());
    if !digits || !rest.chars().all(fits) {
        return None;
    }
    let sign = if text.starts_with('-') { "-" } else { "" };
    Some(format!("{sign}{whole}{}", rest.replace(mark, ".")))
}

/// The digits of `whole` without the `group` between each three; None where they are grouped in another way.
fn ungrouped(whole: &str, group: char) -> Option<String> {
    let (first, rest) = whole.split_once(group)?;
    let begins = (1..=3).contains(&first.len()) && !first.starts_with('0');
    let threes = rest.split(group).all(|three| three.len() == 3);
    (begins && threes).then(|| whole.replace(group, ""))
}

/// The number `text` is written as; None where it is none, or has digits and is beyond what a 64-bit float holds.
pub(crate) fn number(text: &str, dialect: &Dialect) -> Option<f64> {
    let plain = plain(text, dialect)?;
    let number: f64 = plain.parse().ok()?;
    let beyond = number.is_infinite() && plain.contains(|c: char| c.is_ascii_digit());
    (!beyond).then_some(number)
}

impl Decimal {
    /// Whether `c` may stand between thousands beside it: a character that is in no number for another reason.
    pub(crate) fn may_group(self, c: char) -> bool {
        c != self.char() && !c.is_alphanumeric() && !matches!(c, '+' | '-')
    }

    /// Its character.
    pub(crate) fn char(self) -> char {
        match self {
            Self::Point => '.',
            Self::Comma => ',',
        }
    }
}
