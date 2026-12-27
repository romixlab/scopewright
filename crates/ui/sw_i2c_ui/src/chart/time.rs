//! The time between two reads as a person types and reads it, and the size of an hour of them (I2C-6).

use sw_i2c::bench::{EVERY_MAX, EVERY_MIN};
use ww_si::{Bytes, Millis};

/// The units a time is typed in, with the milliseconds in one.
const UNITS: [(&str, f64); 4] = [("ms", 1.0), ("s", 1e3), ("min", 6e4), ("h", 3.6e6)];

/// The time `typed` names: "250 ms", "1.5 s", "2 min"; a bare number is in milliseconds.
///
/// # Errors
///
/// What is wrong with it, as a sentence.
pub(super) fn parse(typed: &str) -> Result<Millis<u32>, String> {
    let typed = typed.trim();
    let end = typed.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(typed.len());
    let (number, unit) = typed.split_at(end);
    let unit = match unit.trim() {
        "" => "ms",
        unit => unit,
    };
    let known = UNITS.iter().find(|(name, _)| *name == unit);
    let (Ok(number), Some((_, size))) = (number.parse::<f64>(), known) else {
        return Err(format!("\"{typed}\" is no time: type one like 250 ms or 2 s"));
    };
    let millis = (number * size).round();
    if !(f64::from(EVERY_MIN.get())..=f64::from(EVERY_MAX.get())).contains(&millis) {
        return Err(format!("The time between two reads is {} to {}", text(EVERY_MIN), text(EVERY_MAX)));
    }
    Ok(Millis::new(millis as u32)) // spirit-level: allow(exact-units-in-bodies) whole, and within the limits checked above
}

/// `every` in the largest unit it is a whole number of: "250 ms", "2 min".
pub(super) fn text(every: Millis<u32>) -> String {
    let whole = |(_, size): &&(&str, f64)| f64::from(every.get()) % size == 0.0;
    let (unit, size) = UNITS.iter().rfind(whole).unwrap_or(&UNITS[0]);
    format!("{} {unit}", f64::from(every.get()) / size)
}

/// `size` in two or three digits: "1.4 MB".
pub(super) fn size_text(size: Bytes<u64>) -> String {
    let mut size = size.get() as f64;
    let mut unit = "B";
    for larger in ["kB", "MB", "GB"] {
        if size < 1e3 {
            break;
        }
        (size, unit) = (size / 1e3, larger);
    }
    if size < 10.0 && unit != "B" {
        format!("{size:.1} {unit}")
    } else {
        format!("{size:.0} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_read_as_it_is_written() {
        for (typed, millis) in [
            ("250 ms", 250),
            ("250", 250),
            (" 2s ", 2_000),
            ("1.5 s", 1_500),
            ("2 min", 120_000),
            ("1 h", 3_600_000),
        ] {
            assert_eq!(parse(typed), Ok(Millis::new(millis)), "{typed}");
        }
        for every in [10, 250, 1_000, 1_500, 120_000, 3_600_000].map(Millis::new) {
            assert_eq!(parse(&text(every)), Ok(every));
        }
        assert_eq!(text(Millis::new(10_000)), "10 s");
    }

    #[test]
    fn what_is_no_time_and_what_is_too_short_say_so() {
        assert!(parse("soon").is_err_and(|why| why.contains("250 ms")));
        assert!(parse("").is_err() && parse("1.2.3 s").is_err() && parse("5 days").is_err());
        assert_eq!(parse("5 ms"), Err("The time between two reads is 10 ms to 1 h".to_owned()));
        assert!(parse("2 h").is_err());
    }

    #[test]
    fn a_size_has_two_or_three_digits() {
        let text = |size| size_text(Bytes::new(size));
        assert_eq!([text(640), text(1_440_000), text(36_000_000)], ["640 B", "1.4 MB", "36 MB"]);
    }
}
