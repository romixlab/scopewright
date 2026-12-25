//! Numbers with their errors, and texts of a module fit to be shown.

use eventfull_table_api::{Measure, SENTENCE_MAX};

/// The digits of a number that has no error.
const DIGITS: usize = 6;
/// The sizes written without a power of ten.
const PLAIN: core::ops::Range<f64> = 1e-4..1e9;
/// The most decimals of a number written without a power of ten.
const DECIMALS_MAX: i32 = 9;

/// `text` of a module as a sentence: cut where it is long, characters that do not show written out.
pub(super) fn said(text: &str) -> String {
    sw_panels::shown(&text.chars().take(SENTENCE_MAX).collect::<String>())
}

/// A field of a settings group as its row is called: `Left out` for `left_out`.
pub(super) fn field_title(field: &str) -> String {
    let words = field.replace('_', " ");
    let mut chars = words.chars();
    let title: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
    sw_panels::shown_name(&title)
}

/// `measure` with `unit`: `1580.2 ± 0.3 1/cm`. The error has one digit, or two where it starts with 1 or 2, and the number
/// ends at the same place.
pub(super) fn measured(measure: Measure, unit: &str) -> String {
    let number = match measure.error {
        Some(error) if error.is_finite() && error > 0.0 => with_error(measure.value, error),
        Some(_) | None => plain(measure.value),
    };
    let unit = sw_panels::shown_name(unit);
    if unit.is_empty() { number } else { format!("{number} {unit}") }
}

/// The power of ten of the first digit of `size`, which is above 0.
fn power(size: f64) -> i32 {
    // the text is exact where a logarithm is off by its last bit
    let text = format!("{size:e}");
    text.split_once('e').and_then(|(_, power)| power.parse().ok()).unwrap_or(0)
}

/// `value` rounded to `digits` digits.
fn rounded(value: f64, digits: usize) -> f64 {
    let text = format!("{value:.*e}", digits.saturating_sub(1));
    text.parse().unwrap_or(value)
}

fn plain(value: f64) -> String {
    let value = rounded(value, DIGITS);
    if value == 0.0 {
        "0".to_owned()
    } else if PLAIN.contains(&value.abs()) {
        value.to_string()
    } else {
        format!("{value:e}")
    }
}

fn with_error(value: f64, error: f64) -> String {
    let first = error / 10f64.powi(power(error));
    let digits = if first < 2.95 { 2 } else { 1 };
    let error = rounded(error, digits);
    let last = power(error) - if digits == 2 { 1 } else { 0 };
    let size = value.abs().max(error);
    if PLAIN.contains(&size) && -last <= DECIMALS_MAX {
        return format!("{} ± {}", ending_at(value, last), ending_at(error, last));
    }
    let of = power(size);
    let scale = 10f64.powi(of);
    format!("({} ± {})e{of}", ending_at(value / scale, last - of), ending_at(error / scale, last - of))
}

/// `value` rounded to the power of ten `last`.
fn ending_at(value: f64, last: i32) -> String {
    let text = if last >= 0 {
        let step = 10f64.powi(last);
        format!("{:.0}", (value / step).round() * step)
    } else {
        format!("{value:.*}", last.unsigned_abs() as usize)
    };
    // a small number below 0 may end as `-0.0`
    match text.strip_prefix('-') {
        Some(size) if size.chars().all(|digit| matches!(digit, '0' | '.')) => size.to_owned(),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: f64, error: Option<f64>) -> String {
        measured(Measure { value, error }, "")
    }

    #[test]
    fn a_number_ends_where_its_error_does() {
        assert_eq!(text(1580.2468, Some(0.3141)), "1580.2 ± 0.3");
        assert_eq!(text(1580.2468, Some(0.1234)), "1580.25 ± 0.12");
        assert_eq!(text(1580.2468, Some(0.0961)), "1580.2 ± 0.1");
        assert_eq!(text(56_789.0, Some(1234.0)), "56800 ± 1200");
        assert_eq!(text(-2.0, Some(40.0)), "0 ± 40");
    }

    #[test]
    fn very_small_and_very_large_numbers_share_a_power_of_ten() {
        assert_eq!(text(1.2341e-7, Some(5e-10)), "(1.234 ± 0.005)e-7");
        assert_eq!(text(6.022e23, Some(3e20)), "(6.022 ± 0.003)e23");
    }

    #[test]
    fn a_number_without_an_error_has_six_digits() {
        assert_eq!(text(1.0 / 3.0, None), "0.333333");
        assert_eq!(text(0.0, None), "0");
        assert_eq!(text(2.5e-7, None), "2.5e-7");
        assert_eq!(measured(Measure { value: 21.5, error: None }, "1/cm"), "21.5 1/cm");
        assert_eq!(text(4.0, Some(0.0)), "4");
    }

    #[test]
    fn a_field_reads_as_its_row_does() {
        assert_eq!(field_title("left_out"), "Left out");
    }
}
