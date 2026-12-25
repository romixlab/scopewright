//! A number of an item as a person reads it: every item's with the decimals its field states, so that nothing jumps
//! from one card to the next.

use crate::FieldValue;
use exact_units::format::{Decimals, FIGURE_SPACE, Field as Form, Held, NoUnit, SignPlace, Value};
use exact_units::units::{Ampere, Hertz, Second, Volt, Watt};
use exact_units::{Prefix, Unit as _, UnitExpr};
use std::borrow::Cow;

/// The decimals of a number whose field states none.
pub const DECIMALS: Decimals = Decimals::significant(4);

/// The unit of `symbol` where a number of it takes a prefix: `ms`, `kHz`. `None` for one written as it is.
fn prefixed(symbol: &str) -> Option<&'static UnitExpr> {
    match symbol {
        "s" => Some(Second::EXPR),
        "Hz" => Some(Hertz::EXPR),
        "V" => Some(Volt::EXPR),
        "A" => Some(Ampere::EXPR),
        "W" => Some(Watt::EXPR),
        _ => None,
    }
}

/// `value` as a person reads it, with the decimals `decimals`: its text and its unit.
///
/// A text and a flag are written as they are, a whole number without decimals and in its own unit, so that a count
/// stays exact.
pub(crate) fn written(value: &FieldValue, decimals: Decimals) -> (String, Cow<'static, str>) {
    match value {
        FieldValue::Text(text) => (text.clone(), Cow::Borrowed("")),
        FieldValue::Flag(flag) => (if *flag { "yes" } else { "no" }.to_owned(), Cow::Borrowed("")),
        FieldValue::Integer { value, unit } => {
            let form = form(Decimals::Places(0)).prefix(Prefix::Unit);
            (plain(form, (*value).into()), unit.clone())
        }
        FieldValue::Number { value, unit } => match (prefixed(unit), decimals) {
            (Some(unit), _) => {
                let text = form(decimals).show(&mut Held::new(), Some(*value), &unit);
                // the places kept for a longer prefix are for a readout: a card's row stands alone
                let unit = text.unit().to_string().trim_end_matches(FIGURE_SPACE).to_owned();
                (text.number().to_string(), Cow::Owned(unit))
            }
            // so many significant digits: a number far from 1 takes a power of ten
            (None, Decimals::Significant(_)) => (plain(form(decimals), (*value).into()), unit.clone()),
            (None, Decimals::Places(_) | Decimals::DownTo { .. }) => {
                (plain(form(decimals).prefix(Prefix::Unit), (*value).into()), unit.clone())
            }
        },
    }
}

/// `n` as a person reads it, its thousands apart by a thin space: `12 345`.
// spirit-level: allow(exact-units-plain-number) the digits of any count, of whatever things
#[must_use]
pub fn count(n: u64) -> String {
    match i64::try_from(n) {
        Ok(n) => plain(form(Decimals::Places(0)).prefix(Prefix::Unit), n.into()),
        Err(_) => n.to_string(),
    }
}

/// The form of every number: its decimals always there, a place for a sign only where there is one.
fn form(decimals: Decimals) -> Form {
    Form::live(decimals).sign(SignPlace::WhenNegative)
}

/// `value` in the form `form`, without a unit.
fn plain(form: Form, value: Value) -> String {
    form.show(&mut Held::new(), Some(value), &NoUnit).number().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(value: f64, unit: &'static str, decimals: Decimals) -> String {
        let (text, unit) = written(&FieldValue::Number { value, unit: unit.into() }, decimals);
        if unit.is_empty() { text } else { format!("{text} {unit}") }
    }

    #[test]
    fn a_number_keeps_the_decimals_its_field_states() {
        let one = Decimals::Places(1);
        assert_eq!(number(-12.041, "dBFS", one), "−12.0 dBFS");
        assert_eq!(number(-9.0, "dBFS", one), "−9.0 dBFS", "a whole number has them too");
        assert_eq!(number(0.0004, "dB", one), "0.0 dB", "and none takes a power of ten");
    }

    #[test]
    fn a_unit_of_the_si_takes_a_prefix() {
        let rise = Decimals::DownTo { step: -6, most: 1 };
        assert_eq!(number(0.0011, "s", rise), "1.1 ms");
        assert_eq!(number(0.000_5, "s", rise), "500 µs", "no digits below 1 µs");
        assert_eq!(number(12_000.0, "Hz", Decimals::Places(1)), "12.0 kHz");
    }

    #[test]
    fn significant_digits_take_a_power_of_ten() {
        assert_eq!(number(0.000_01, "FS²·s", Decimals::significant(3)), "10.00e−6 FS²·s");
    }

    #[test]
    fn a_count_of_anything_has_its_thousands_apart() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(25_310), "25\u{2009}310");
        assert_eq!(count(u64::MAX), "18446744073709551615", "past what the format holds it is written as it is");
    }

    #[test]
    fn a_count_is_exact() {
        let count = |value| written(&FieldValue::Integer { value, unit: "B".into() }, DECIMALS);
        assert_eq!(count(13), ("13".to_owned(), "B".into()));
        assert_eq!(count(12_345), ("12\u{2009}345".to_owned(), "B".into()), "thousands stand apart, no kB");
    }

    #[test]
    fn a_flag_and_a_text_are_words() {
        assert_eq!(written(&FieldValue::Flag(true), DECIMALS).0, "yes");
        assert_eq!(written(&FieldValue::Text("over".to_owned()), DECIMALS).0, "over");
    }
}
