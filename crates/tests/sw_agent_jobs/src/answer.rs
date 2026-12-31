//! What an agent's last answer says, as far as plain code can tell: numbers and links.

use exact_units::Fixed;
use exact_units::prefix::Micro;
use exact_units::units::Ampere;

/// A current an answer is to tell.
pub type Current = Fixed<Ampere, Micro, u32>;

/// The words an answer may write a small count with.
const WORDS: [&str; 21] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];

/// Whether `answer` holds a number within `off` of `wanted`, in digits or, for a small count, as a word.
// spirit-level: allow(exact-units-plain-number) numbers of a text, whose units the caller knows
pub fn says(answer: &str, wanted: f64, off: f64) -> bool {
    let is_wanted = |number: f64| (number - wanted).abs() <= off;
    let words = answer.split(|letter: char| !letter.is_alphabetic()).map(str::to_lowercase);
    let mut counts = words
        .filter_map(|word| WORDS.iter().position(|known| *known == word))
        .filter_map(|at| u32::try_from(at).ok());
    numbers(answer).into_iter().any(is_wanted) || counts.any(|count| is_wanted(f64::from(count)))
}

/// Whether `answer` tells the current `wanted` to within `off`, in milliamperes or in amperes.
pub fn says_current(answer: &str, wanted: Current, off: Current) -> bool {
    let told_in = |unit: f64| says(answer, f64::from(wanted.get()) / unit, f64::from(off.get()) / unit);
    told_in(1e3) || told_in(1e6)
}

/// The numbers written in digits, `2,875.25` and `2 875.25` as one.
fn numbers(answer: &str) -> Vec<f64> {
    let letters: Vec<char> = answer.chars().collect();
    let digit_at = |at: usize| letters.get(at).is_some_and(char::is_ascii_digit);
    let mut found = vec![String::new()];
    for (at, letter) in letters.iter().enumerate() {
        let is_inside = at > 0 && digit_at(at - 1) && digit_at(at + 1);
        let is_group = is_inside && (2..=3).all(|on| digit_at(at + on)) && !digit_at(at + 4);
        match letter {
            '0'..='9' => found.last_mut().into_iter().for_each(|number| number.push(*letter)),
            '.' if is_inside => found.last_mut().into_iter().for_each(|number| number.push('.')),
            ',' | ' ' | '\u{202f}' | '\u{a0}' if is_group => {}
            _ => found.push(String::new()),
        }
    }
    found.iter().filter_map(|number| number.parse().ok()).collect()
}

/// The numbers of the links `sw:12/the-reset` in `answer`.
pub fn links(answer: &str) -> Vec<u32> {
    let after = answer.split("sw:").skip(1);
    after
        .filter_map(|text| text.split(|letter: char| !letter.is_ascii_digit()).next()?.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{links, says};

    #[test]
    fn a_number_is_found_as_people_write_it() {
        assert!(says("The top speed is **2,875.25 rpm**.", 2_875.25, 0.01));
        assert!(says("It has twelve clicks", 12.0, 0.0));
        assert!(says("At 0.26 A.", 0.26, 0.001));
        assert!(!says("At 1.260 s, 12 mA", 260.0, 0.5));
    }

    #[test]
    fn a_link_is_found_by_its_number() {
        assert_eq!(links("See sw:12/the-log and [it](sw:3/x)."), [12, 3]);
    }
}
