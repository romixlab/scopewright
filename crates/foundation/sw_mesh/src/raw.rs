//! Numbers out of bytes and texts; what is not there is none.

use crate::{MeshError, Spot};
use exact_units::IndexFrom1;

fn field<const LEN: usize>(bytes: &[u8], at: usize) -> Option<[u8; LEN]> {
    bytes.get(at..)?.first_chunk().copied()
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    field(bytes, at).map(u16::from_le_bytes)
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    field(bytes, at).map(u32::from_le_bytes)
}

pub(crate) fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    field(bytes, at).map(u64::from_le_bytes)
}

pub(crate) fn f32_at(bytes: &[u8], at: usize) -> Option<f32> {
    field(bytes, at).map(f32::from_le_bytes)
}

/// The number a text says; none for infinity and for what is no number.
pub(crate) fn number(text: &str) -> Option<f64> {
    text.parse().ok().filter(|number: &f64| number.is_finite())
}

/// The line with this many lines before it.
pub(crate) fn line(before: u32) -> Spot {
    IndexFrom1::try_new(before.saturating_add(1)).map_or(Spot::File, Spot::Line)
}

/// The words of a text file, with their lines.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Words<'t> {
    rest: &'t [u8],
    /// Lines ended so far.
    ended: u32,
}

impl<'t> Words<'t> {
    pub(crate) const fn new(text: &'t [u8]) -> Self {
        Self { rest: text, ended: 0 }
    }

    /// Where the next word is looked for.
    pub(crate) fn spot(&self) -> Spot {
        line(self.ended)
    }

    /// The next word, on whatever line.
    pub(crate) fn next(&mut self) -> Option<&'t [u8]> {
        let blank = self.rest.iter().take_while(|byte| byte.is_ascii_whitespace()).count();
        let (blank, rest) = self.rest.split_at(blank);
        self.ended += (blank.split(|byte| *byte == b'\n').count() - 1) as u32;
        let (word, rest) = rest.split_at(rest.iter().take_while(|byte| !byte.is_ascii_whitespace()).count());
        self.rest = rest;
        (!word.is_empty()).then_some(word)
    }

    /// The rest of the line.
    pub(crate) fn line(&mut self) -> &'t [u8] {
        let (line, rest) = self.rest.split_at(self.rest.iter().take_while(|byte| **byte != b'\n').count());
        self.rest = rest;
        line.trim_ascii()
    }

    /// The next word, which must be `word` in letters of any size.
    pub(crate) fn expect(&mut self, word: &'static str) -> Result<(), MeshError> {
        match self.next() {
            Some(found) if found.eq_ignore_ascii_case(word.as_bytes()) => Ok(()),
            Some(_) => Err(MeshError::Expected { spot: self.spot(), what: word }),
            None => Err(MeshError::Cut("a facet")),
        }
    }

    /// The next word, which must be a number.
    pub(crate) fn number(&mut self) -> Result<f64, MeshError> {
        let word = self.next().ok_or(MeshError::Cut("a facet"))?;
        let number = std::str::from_utf8(word).ok().and_then(number);
        number.ok_or_else(|| MeshError::Expected { spot: self.spot(), what: "a number" })
    }

    /// The next three words, which must be numbers.
    pub(crate) fn numbers(&mut self) -> Result<[f64; 3], MeshError> {
        Ok([self.number()?, self.number()?, self.number()?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbers_are_numbers() {
        assert_eq!(number("-1.5e3"), Some(-1500.0));
        for text in ["nan", "NaN", "inf", "-infinity", "1e999", "", "1,5", "0x10"] {
            assert_eq!(number(text), None, "{text}");
        }
    }

    #[test]
    fn words_know_their_line() {
        let mut words = Words::new(b"one\r\n\n  two three four\nfive");
        assert_eq!((words.next(), words.spot()), (Some(&b"one"[..]), line(0)));
        assert_eq!((words.next(), words.spot()), (Some(&b"two"[..]), line(2)));
        assert_eq!(words.line(), b"three four");
        assert_eq!((words.next(), words.spot()), (Some(&b"five"[..]), line(3)));
        assert_eq!(words.next(), None);
    }

    #[test]
    fn a_field_past_the_end_is_none() {
        assert_eq!(u16_at(&[1, 2, 3], 1), Some(0x0302));
        assert_eq!(u32_at(&[1, 2, 3], 0), None);
        assert_eq!(u64_at(&[0; 8], usize::MAX), None);
    }
}
