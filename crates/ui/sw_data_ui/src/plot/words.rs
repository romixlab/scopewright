//! What a plot says in words.

use eventfull_dataset::{RowCount, Unit};
use eventfull_dataset_view::PlotAxis;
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
const DIGITS: i32 = 6;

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

/// `value` in six digits: `6.02`, `1000000`, `2.5e-7`.
pub(super) fn number(value: f64) -> String {
    let size = value.abs();
    if size == 0.0 {
        return "0".to_owned();
    }
    if !(1e-4..1e9).contains(&size) {
        let text = format!("{value:.*e}", (DIGITS - 1).unsigned_abs() as usize);
        let Some((digits, exponent)) = text.split_once('e') else {
            return text;
        };
        return format!("{}e{exponent}", trimmed(digits));
    }
    // a size between 1e-4 and 1e9 has a power of ten from -4 to 9
    let before = size.log10().floor() as i32;
    let decimals = (DIGITS - 1 - before).clamp(0, 9).unsigned_abs() as usize;
    trimmed(&format!("{value:.decimals$}")).to_owned()
}

/// `digits` without zeros at the end of a fraction.
fn trimmed(digits: &str) -> &str {
    if digits.contains('.') {
        digits.trim_end_matches('0').trim_end_matches('.')
    } else {
        digits
    }
}

/// `value` with its unit: `6.02 dB`.
pub(super) fn amount(value: f64, unit: &Unit) -> String {
    let unit = sw_panels::shown_name(unit.symbol());
    if unit.is_empty() {
        number(value)
    } else {
        format!("{} {unit}", number(value))
    }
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
            (-0.000_25, "-0.00025"),
            (1e6, "1000000"),
            (123_456.789, "123457"),
            (2.5e-7, "2.5e-7"),
            (1e12, "1e12"),
            (f64::INFINITY, "inf"),
        ];
        for (value, text) in written {
            assert_eq!(number(value), text);
        }
    }

    #[test]
    fn a_long_label_is_cut() {
        assert_eq!(tick("B7"), "B7");
        assert_eq!(tick(&"x".repeat(100)).chars().count(), TICK_CHARS_MAX + 1);
    }
}
