//! Lengths of time and texts as a note writes them.

/// Longest name of a message in a chart, in characters: an arrow has room for no more.
const NAME_CHARS_MAX: usize = 40;

use core::time::Duration;

/// `time` with three digits and the unit that suits it: `4.62 ms`.
pub(crate) fn length(time: Duration) -> String {
    let time = time.as_secs_f64();
    let units = [(1.0, "s"), (1e-3, "ms"), (1e-6, "µs"), (1e-9, "ns")];
    let (size, unit) = units.into_iter().find(|(size, _)| time >= *size).unwrap_or((1e-9, "ns"));
    let value = time / size;
    let decimals = match value {
        v if v >= 100.0 => 0,
        v if v >= 10.0 => 1,
        _ => 2,
    };
    format!("{value:.decimals$} {unit}")
}

/// `text` on one line, cut where an arrow has no room for more.
pub(crate) fn name(text: &str) -> String {
    let mut line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(NAME_CHARS_MAX).collect();
    if text.chars().nth(NAME_CHARS_MAX).is_some() {
        line.push('…');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_has_three_digits_and_its_unit() {
        let told = [2_500_000_000, 4_621_300, 123_000, 12_340, 0].map(|nanos| length(Duration::from_nanos(nanos)));
        assert_eq!(told, ["2.50 s", "4.62 ms", "123 µs", "12.3 µs", "0.00 ns"]);
    }

    #[test]
    fn a_long_name_is_cut_and_stays_on_one_line() {
        assert_eq!(name("a\nb"), "a b");
        assert_eq!(name(&"x".repeat(50)).chars().count(), NAME_CHARS_MAX + 1);
    }
}
