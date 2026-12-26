//! What a plot says in words.

use eventfull_dataset::{RowCount, RowIndex, Unit};
use eventfull_dataset_view::PlotAxis;
use eventfull_view::histogram::raised;
use eventfull_view::series::LaneDigits;
use std::fmt::Display;

/// A table without a measured column of numbers.
pub(super) const NOTHING: &str = "This table has no measured column of numbers, so there is nothing to plot.";
/// A table that grows and has no row yet.
pub(super) const NO_ROWS_YET: &str = "No rows yet. The plot begins with the first one.";
/// A table that ended without a row.
pub(super) const NO_ROWS: &str = "This table has no rows, so there is nothing to plot.";
/// A table of one row.
pub(super) const ONE_ROW: &str = "The table has one row, so there is no line to draw.";

/// The most characters of an error that is shown.
const ERROR_CHARS_MAX: usize = 200;
/// The most characters of a label along an axis.
const TICK_CHARS_MAX: usize = 24;
/// How many digits of a value are written.
const DIGITS: u8 = 6;
/// The sizes of a number that is written in its unit without a prefix.
const PLAIN: core::ops::Range<f64> = 0.1..1000.0;

/// `error` as a sentence shows it: cut where it is long, characters that do not show written out.
pub(super) fn said(error: &impl Display) -> String {
    sw_panels::shown(&error.to_string().chars().take(ERROR_CHARS_MAX).collect::<String>())
}

/// `text` as a label of an axis: one of a cell may be of any length.
pub(super) fn tick(text: &str) -> String {
    let mut chars = text.chars();
    let mut short: String = chars.by_ref().take(TICK_CHARS_MAX).collect();
    if chars.next().is_some() {
        short.push('…');
    }
    sw_panels::shown(&short)
}

/// `value` in six digits, `6.02` or `2.5×10⁻⁷`, and its unit with the prefix that suits it: `8` and `kHz`.
pub(super) fn parted(value: f64, unit: &Unit) -> (String, String) {
    let unit = sw_panels::shown_name(unit.symbol());
    if value == 0.0 {
        return ("0".to_owned(), unit);
    }
    if !value.is_finite() {
        return (value.to_string(), unit);
    }
    // a number that reads well keeps the unit of its table: 0.5 V beside 3 V, not 500 mV
    let is_plain = PLAIN.contains(&value.abs());
    let scaled = if is_plain { "" } else { unit.as_str() };
    let text = LaneDigits::of_value(value, DIGITS, scaled).value_text(value, scaled);
    let (number, prefixed) = text.split_once(' ').unwrap_or((&text, ""));
    let unit = if is_plain { &unit } else { prefixed };
    let (digits, power) = number.find('e').map_or((number, ""), |at| number.split_at(at));
    (raised(format!("{}{power}", trimmed(digits))), unit.to_owned())
}

/// `digits` without zeros at the end of a fraction.
fn trimmed(digits: &str) -> &str {
    if digits.contains('.') {
        digits.trim_end_matches('0').trim_end_matches('.')
    } else {
        digits
    }
}

/// `value` with its unit in the prefix that suits it: `6.02 dB`, `8 kHz`.
pub(super) fn amount(value: f64, unit: &Unit) -> String {
    let (number, unit) = parted(value, unit);
    if unit.is_empty() { number } else { format!("{number} {unit}") }
}

/// The values of `axis` that its log scale has no place for, counted.
pub(super) fn left_out(axis: &PlotAxis) -> Option<String> {
    axis.left_out()?;
    let title = sw_panels::shown_name(&axis.title);
    Some(match axis.not_positive.get() {
        1 => format!("1 value at or below 0 has no place on the log axis of {title}."),
        count => format!("{count} values at or below 0 have no place on the log axis of {title}."),
    })
}

/// That no value of `axis` is there, where `cells` cells stand on it.
pub(super) fn all_missing(axis: &PlotAxis, cells: u64) -> Option<String> {
    let is_empty = cells > 0 && axis.missing.get() >= cells;
    is_empty.then(|| format!("Every value of {} is missing.", sw_panels::shown_name(&axis.title)))
}

/// `text` with a capital at its start.
pub(super) fn first_upper(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// What a card calls a row without a label: `Row 8`.
pub(super) fn row(row: RowIndex) -> String {
    format!("Row {}", row.get().saturating_add(1))
}

/// `1 row`, `7 rows`.
pub(super) fn rows(count: RowCount) -> String {
    let count = count.get();
    if count == 1 { "1 row".to_owned() } else { format!("{count} rows") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_has_six_digits_and_no_zeros_after_them() {
        let written = [
            (0.0, "0"),
            (6.020_599_9, "6.0206"),
            (-0.002_5, "\u{2212}0.0025"),
            (1e5, "100\u{2009}000"),
            (123_456.789, "123\u{2009}457"),
            (2.5e-7, "250\u{d7}10\u{207b}\u{2079}"),
            (1e12, "1\u{d7}10\u{b9}\u{b2}"),
            (f64::INFINITY, "inf"),
        ];
        for (value, text) in written {
            assert_eq!(amount(value, &Unit::none()), text);
        }
    }

    #[test]
    fn an_amount_has_the_prefix_that_suits_it() {
        for (value, unit, text) in [
            (8000.0, "Hz", "8 kHz"),
            (2.5e-7, "A", "250 nA"),
            (0.5, "V", "0.5 V"),
            (-0.05, "V", "\u{2212}50 mV"),
            (6.02, "dB", "6.02 dB"),
            (0.0, "V", "0 V"),
        ] {
            assert_eq!(amount(value, &Unit::from(unit)), text);
        }
    }

    #[test]
    fn a_long_label_is_cut() {
        assert_eq!(tick("B7"), "B7");
        assert_eq!(tick(&"x".repeat(100)).chars().count(), TICK_CHARS_MAX + 1);
    }
}
