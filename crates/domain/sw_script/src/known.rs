//! The texts of scripts this person, or an agent of theirs, wrote on this PC, or the person ran here. A script that came
//! with someone else's project is not among them: as an analysis or a decoder it waits for a first run. Those that come with
//! the app are known on every PC ([shipped](crate::shipped)).

use crate::shipped::is_shipped_hash;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::fmt::Write as _;

/// Most texts remembered; the oldest goes first, and then waits for a run again.
pub const KNOWN_MAX: usize = 4096;

/// The SHA-256 of a text.
type Hash = [u8; 32];

/// The hash of one text, for a caller that asks about the same text again and again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextHash(Hash);

impl TextHash {
    /// The hash of `text`.
    #[must_use]
    pub fn of(text: &str) -> Self {
        Self(hash(text))
    }

    /// Its 64 hex digits.
    #[must_use]
    pub fn to_hex(self) -> String {
        hex(&self.0)
    }

    /// The hash of these 64 hex digits; `None` for anything else.
    #[must_use]
    pub fn from_hex(digits: &str) -> Option<Self> {
        read(digits).map(Self)
    }

    /// Its first 64 bits, which tell one text from another.
    #[must_use]
    pub fn first(self) -> u64 {
        let [a, b, c, d, e, f, g, h, ..] = self.0;
        u64::from_be_bytes([a, b, c, d, e, f, g, h])
    }
}

/// The texts known on this PC, each as its SHA-256. The app keeps them apart from every project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known(VecDeque<Hash>);

impl Known {
    /// Remembers `text`, which the person or an agent of theirs wrote or ran.
    pub fn add(&mut self, text: &str) {
        self.keep(hash(text));
    }

    /// Whether `text` may run by itself when its input grows.
    #[must_use]
    pub fn holds(&self, text: &str) -> bool {
        self.holds_hash(TextHash::of(text))
    }

    /// [Self::holds] for the text of `hash`.
    #[must_use]
    pub fn holds_hash(&self, hash: TextHash) -> bool {
        self.0.contains(&hash.0) || is_shipped_hash(hash)
    }

    /// Reads what [Self::to_text] wrote. A line that is no hash is passed over: its text waits for a run again.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut known = Self::default();
        text.lines().filter_map(read).for_each(|hash| known.keep(hash));
        known
    }

    /// One line of 64 hex digits per text, the oldest first.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for hash in &self.0 {
            text.push_str(&hex(hash));
            text.push('\n');
        }
        text
    }

    /// Puts `hash` last, as the newest.
    fn keep(&mut self, hash: Hash) {
        self.0.retain(|known| *known != hash);
        while self.0.len() >= KNOWN_MAX {
            self.0.pop_front();
        }
        self.0.push_back(hash);
    }
}

fn hex(hash: &Hash) -> String {
    let mut text = String::with_capacity(64);
    for byte in hash {
        // writing to a String cannot fail
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn hash(text: &str) -> Hash {
    Sha256::digest(text.as_bytes()).into()
}

/// The hash a line holds; `None` for any other line.
fn read(line: &str) -> Option<Hash> {
    let digits = line.trim().as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let mut hash = Hash::default();
    for (byte, pair) in hash.iter_mut().zip(digits.chunks_exact(2)) {
        let [high, low] = pair else { return None };
        *byte = (digit(*high)? << 4) | digit(*low)?;
    }
    Some(hash)
}

fn digit(digit: u8) -> Option<u8> {
    char::from(digit).to_digit(16).and_then(|value| u8::try_from(value).ok())
}

#[cfg(test)]
mod tests {
    use super::{KNOWN_MAX, Known};

    #[test]
    fn what_is_known_survives_its_file() {
        let mut known = Known::default();
        known.add("fn analyse(input, settings) {}");
        known.add("fn feed(chunk, out) {}");
        let read = Known::parse(&known.to_text());
        assert_eq!(read, known, "the file gives the same texts in the same order");
        assert!(read.holds("fn feed(chunk, out) {}"), "a text that was added is known");
        assert!(!read.holds("fn feed(chunk, out) { }"), "a text with one more space is another text");
    }

    #[test]
    fn a_damaged_file_makes_nothing_known() {
        let odd = format!("{}\n{}\n\u{e9}\n+f", "g".repeat(64), "\u{e9}".repeat(32));
        assert_eq!(Known::parse(&odd), Known::default(), "a line that is no hash is passed over");
    }

    #[test]
    fn the_oldest_text_goes_first() {
        let mut known = Known::default();
        (0..=KNOWN_MAX).for_each(|number| known.add(&number.to_string()));
        assert!(!known.holds("0"), "the oldest made room");
        assert!(known.holds("1") && known.holds(&KNOWN_MAX.to_string()), "the others stay");
    }
}
