//! The text of a filter.

use super::{Compare, FilterError, Test};
use sw_dissect::{DISSECTORS, ValueKind};
use ww_si::Bytes;

/// The comparisons, each longer one before the one it begins with.
const COMPARISONS: [(&str, Compare); 12] = [
    ("==", Compare::Equal),
    ("!=", Compare::Unequal),
    ("<=", Compare::AtMost),
    (">=", Compare::AtLeast),
    ("<", Compare::Less),
    (">", Compare::Greater),
    ("eq ", Compare::Equal),
    ("ne ", Compare::Unequal),
    ("le ", Compare::AtMost),
    ("ge ", Compare::AtLeast),
    ("lt ", Compare::Less),
    ("gt ", Compare::Greater),
];

/// Reads the test of the filter `text`; `None` for an empty one.
pub(super) fn test(text: &str) -> Result<Option<Test>, FilterError> {
    let rest = text.trim();
    if rest.is_empty() {
        return Ok(None);
    }
    // where a part of the text begins in it
    let at = |part: &str| Bytes::new(u32::try_from(part.as_ptr().addr().saturating_sub(text.as_ptr().addr())).unwrap_or(u32::MAX));
    if rest.starts_with(['!', '(']) || rest.starts_with("not ") {
        return Err(FilterError::NotYet { at: at(rest), what: "not and parentheses" });
    }
    let (name, after) = split(rest, |letter| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '_' | '-'));
    let is_layer = name == "frame" || DISSECTORS.iter().any(|dissector| dissector.name == name);
    let kind = sw_dissect::fields().find(|field| field.is_called(name)).map(|field| field.kind);
    if !is_layer && kind.is_none() {
        let why = if name.is_empty() {
            "the name of a field is expected".to_owned()
        } else {
            format!("no field is called {name}")
        };
        return Err(FilterError::Wrong { at: at(rest), why });
    }
    let rest = after.trim_start();
    if rest.is_empty() {
        return Ok(Some(Test::Has(name.to_owned())));
    }
    let Some((after, compare)) = COMPARISONS.iter().find_map(|(sign, compare)| Some((rest.strip_prefix(sign)?, *compare))) else {
        return Err(unread(at(rest), rest));
    };
    match kind {
        Some(ValueKind::Number | ValueKind::Hex | ValueKind::Flag) => {}
        Some(_) => return Err(FilterError::NotYet { at: at(rest), what: "a field that is no number" }),
        None => {
            return Err(FilterError::Wrong {
                at: at(rest),
                why: format!("{name} is a layer, which has no value"),
            });
        }
    }
    let after = after.trim_start();
    let (number, left) = split(after, |letter| letter.is_ascii_alphanumeric());
    let value = number
        .strip_prefix("0x")
        .map_or_else(|| number.parse().ok(), |hex| u64::from_str_radix(hex, 16).ok());
    let Some(value) = value else {
        return Err(FilterError::Wrong {
            at: at(after),
            why: "a whole number is expected, as 53 or 0x35".to_owned(),
        });
    };
    let left = left.trim_start();
    if !left.is_empty() {
        return Err(unread(at(left), left));
    }
    Ok(Some(Test::Is(name.to_owned(), compare, value)))
}

/// `text` up to the first letter that is not `within`, and the rest.
fn split(text: &str, within: impl Fn(char) -> bool) -> (&str, &str) {
    text.split_at(text.find(|letter| !within(letter)).unwrap_or(text.len()))
}

/// What to say of `rest`, which stands at `at` where a comparison or the end is expected.
fn unread(at: Bytes<u32>, rest: &str) -> FilterError {
    if ["&&", "||", "and ", "or "].iter().any(|word| rest.starts_with(word)) {
        return FilterError::NotYet { at, what: "more than one comparison" };
    }
    if ["in ", "in{", "contains ", "matches ", "~"].iter().any(|word| rest.starts_with(word)) {
        return FilterError::NotYet { at, what: "sets, contains and matches" };
    }
    FilterError::Wrong { at, why: "a comparison is expected, as == or <".to_owned() }
}
