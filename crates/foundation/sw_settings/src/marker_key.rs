//! The key that places a marker on the timeline (TL-377).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The key that places a marker on the timeline: a letter, alone or with Shift or Alt, written `"M"`, `"Shift+M"` or
/// `"Alt+M"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[schemars(with = "String")]
pub struct MarkerKey {
    letter: char,
    held: Held,
}

/// What is held down with the letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Nothing,
    Shift,
    Alt,
}

impl MarkerKey {
    /// The letters the timeline has keys on, with Shift or Alt too.
    pub const TAKEN: [char; 7] = ['A', 'C', 'J', 'K', 'L', 'N', 'P'];

    /// The letter, a capital.
    pub const fn letter(self) -> char {
        self.letter
    }

    /// Whether Shift is held with it.
    pub const fn has_shift(self) -> bool {
        matches!(self.held, Held::Shift)
    }

    /// Whether Alt is held with it.
    pub const fn has_alt(self) -> bool {
        matches!(self.held, Held::Alt)
    }
}

impl Default for MarkerKey {
    fn default() -> Self {
        Self { letter: 'M', held: Held::Nothing }
    }
}

impl core::fmt::Display for MarkerKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let held = match self.held {
            Held::Nothing => "",
            Held::Shift => "Shift+",
            Held::Alt => "Alt+",
        };
        write!(f, "{held}{}", self.letter)
    }
}

impl From<MarkerKey> for String {
    fn from(key: MarkerKey) -> Self {
        key.to_string()
    }
}

impl TryFrom<String> for MarkerKey {
    type Error = String;

    fn try_from(written: String) -> Result<Self, String> {
        let (held, letter) = match written.split_once('+') {
            None => (Held::Nothing, written.as_str()),
            Some((held, letter)) if held.trim().eq_ignore_ascii_case("shift") => (Held::Shift, letter),
            Some((held, letter)) if held.trim().eq_ignore_ascii_case("alt") => (Held::Alt, letter),
            Some(_) => return Err(format!("a marker's key takes Shift or Alt with its letter, not \"{written}\"")),
        };
        let mut letters = letter.trim().chars();
        let letter = match (letters.next(), letters.next()) {
            (Some(letter), None) if letter.is_ascii_alphabetic() => letter.to_ascii_uppercase(),
            _ => return Err(format!("a marker's key is a letter from A to Z, such as \"M\" or \"Shift+M\", not \"{written}\"")),
        };
        if Self::TAKEN.contains(&letter) {
            return Err(format!("{letter} does something else on the timeline: take another letter"));
        }
        Ok(Self { letter, held })
    }
}

#[cfg(test)]
mod tests {
    use super::MarkerKey;

    #[test]
    fn a_key_reads_as_it_is_written() {
        for (written, shown) in [("M", "M"), ("m", "M"), ("shift+b", "Shift+B"), ("Alt + M", "Alt+M")] {
            let key = MarkerKey::try_from(written.to_owned()).expect(written);
            assert_eq!(key.to_string(), shown);
            assert_eq!(MarkerKey::try_from(shown.to_owned()), Ok(key));
        }
        assert_eq!(MarkerKey::default().to_string(), "M");
    }

    #[test]
    fn a_key_that_is_no_letter_or_taken_is_refused() {
        for written in ["", "MM", "1", "Ctrl+M", "Shift+", "Shift+Alt+M", "C", "Shift+C", "p"] {
            assert!(MarkerKey::try_from(written.to_owned()).is_err(), "{written}");
        }
    }
}
