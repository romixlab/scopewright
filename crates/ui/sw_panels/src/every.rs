//! The time between two turns of something done again and again, as a person types and reads it: "250 ms", "1 h".

use ww_si::Millis;

/// The units a time is typed in, with the milliseconds in one.
const UNITS: [(&str, f64); 4] = [("ms", 1.0), ("s", 1e3), ("min", 6e4), ("h", 3.6e6)];

/// The time `typed` names: "250 ms", "1.5 s", "2 min"; a bare number is in milliseconds. It lies from `min` to `max`, and
/// `turns` names what it is between: "reads".
///
/// # Errors
///
/// What is wrong with it, as a sentence.
pub fn parse(typed: &str, (min, max): (Millis<u32>, Millis<u32>), turns: &str) -> Result<Millis<u32>, String> {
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
    if !(f64::from(min.get())..=f64::from(max.get())).contains(&millis) {
        return Err(format!("The time between two {turns} is {} to {}", text(min), text(max)));
    }
    Ok(Millis::new(millis as u32)) // spirit-level: allow(exact-units-in-bodies) whole, and within the limits checked above
}

/// `every` in the largest unit it is a whole number of: "250 ms", "2 min".
pub fn text(every: Millis<u32>) -> String {
    let whole = |(_, size): &&(&str, f64)| f64::from(every.get()) % size == 0.0;
    let (unit, size) = UNITS.iter().rfind(whole).unwrap_or(&UNITS[0]);
    format!("{} {unit}", f64::from(every.get()) / size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(typed: &str) -> Result<Millis<u32>, String> {
        parse(typed, (Millis::new(10), Millis::new(3_600_000)), "reads")
    }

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
            assert_eq!(read(typed), Ok(Millis::new(millis)), "{typed}");
        }
        for every in [10, 250, 1_000, 1_500, 120_000, 3_600_000].map(Millis::new) {
            assert_eq!(read(&text(every)), Ok(every));
        }
        assert_eq!(text(Millis::new(10_000)), "10 s");
    }

    #[test]
    fn what_is_no_time_and_what_is_too_short_say_so() {
        assert!(read("soon").is_err_and(|why| why.contains("250 ms")));
        assert!(read("").is_err() && read("1.2.3 s").is_err() && read("5 days").is_err());
        assert_eq!(read("5 ms"), Err("The time between two reads is 10 ms to 1 h".to_owned()));
        assert!(read("2 h").is_err());
    }
}
