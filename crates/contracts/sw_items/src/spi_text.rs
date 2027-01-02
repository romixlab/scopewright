//! An SPI transfer as text, the same wherever a person or an agent reads it, and as the bytes of each side.

use crate::spi::{SPI_WORD_BITS_MAX, SpiBits, SpiOutcomeOwned, SpiTransferOwned, SpiWord};
use core::fmt;
use ww_si::Count;
use ww_si::units::Bit;

/// The bytes of a side do not fit words of this size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitsError {
    /// No word has so many bits.
    Word(Count<Bit, u8>),
    /// The two sides hold a different number of words, or the last word lacks bytes.
    Uneven,
}

impl fmt::Display for BitsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Word(bits) => write!(f, "a word has 1 to {} bits, not {}", SPI_WORD_BITS_MAX.get(), bits.get()),
            Self::Uneven => f.write_str("the bytes do not make whole words on both sides"),
        }
    }
}

impl core::error::Error for BitsError {}

/// The bytes a word of `word` bits travels as.
fn stride(word: Count<Bit, u8>) -> Result<usize, BitsError> {
    match word.get() {
        1..=8 => Ok(1),
        9..=16 => Ok(2),
        17..=32 => Ok(4),
        _ => Err(BitsError::Word(word)),
    }
}

/// One side's words of `bytes`, each little-endian over `stride` bytes as `ww_spi` sends them.
fn side(bytes: &[u8], stride: usize) -> Vec<SpiBits> {
    let word = |bytes: &[u8]| bytes.iter().rev().fold(0_u32, |value, byte| (value << 8) | u32::from(*byte));
    bytes.chunks_exact(stride).map(|bytes| SpiBits::known(word(bytes))).collect()
}

impl SpiWord {
    /// The words of `bits` bits that the bytes `mosi` and `miso` of the interface `ww_spi` hold, their times unknown. A side
    /// without bytes was not watched.
    ///
    /// # Errors
    ///
    /// [BitsError] when no word has `bits` bits or the bytes make no whole words.
    pub fn of_bytes(bits: Count<Bit, u8>, mosi: &[u8], miso: &[u8]) -> Result<Vec<Self>, BitsError> {
        let stride = stride(bits)?;
        let words = mosi.len().max(miso.len()) / stride;
        for bytes in [mosi, miso] {
            if !bytes.is_empty() && bytes.len() != words * stride {
                return Err(BitsError::Uneven);
            }
        }
        let (mosi, miso) = (side(mosi, stride), side(miso, stride));
        let word = |at: usize| Self {
            time: None,
            clocked: bits,
            glitched: false,
            mosi: mosi.get(at).copied(),
            miso: miso.get(at).copied(),
        };
        Ok((0..words).map(word).collect())
    }

    /// Whether fewer bits were clocked than a word of `word` bits has.
    #[must_use]
    pub fn is_unfinished(&self, word: Count<Bit, u8>) -> bool {
        self.clocked.get() < word.get()
    }
}

impl SpiBits {
    /// The word in hex, as many digits as `word` bits take: `9F`. A digit with an unknown bit is `x`.
    #[must_use]
    pub fn text(self, word: Count<Bit, u8>) -> String {
        let digits = u32::from(word.get().min(SPI_WORD_BITS_MAX.get())).div_ceil(4).max(1);
        let digit = |at: u32| {
            if (self.unknown >> (at * 4)) & 0xF == 0 {
                format!("{:X}", (self.value >> (at * 4)) & 0xF)
            } else {
                "x".to_owned()
            }
        };
        (0..digits).rev().map(digit).collect()
    }
}

impl SpiOutcomeOwned {
    /// How it ended, in a few words.
    #[must_use]
    pub fn said(&self) -> String {
        match self {
            Self::Done => "done".to_owned(),
            Self::Cut => "cut by the device".to_owned(),
            Self::Lost => "its end is not recorded".to_owned(),
            Self::Failed { error } => format!("failed: {}", error.as_str()),
            Self::Unknown(_) => "of a later version".to_owned(),
        }
    }
}

impl SpiTransferOwned {
    /// The words of the side `of` picks in hex, a space between two, an unfinished one with its bits: `9F 00 A0(3 bits)`;
    /// empty for a side nobody watched.
    #[must_use]
    pub fn side_text(&self, of: impl Fn(&SpiWord) -> Option<SpiBits>) -> String {
        self.side_words(of).join(" ")
    }

    /// The words of the side `of` picks, each as [Self::side_text] writes it.
    #[must_use]
    pub fn side_words(&self, of: impl Fn(&SpiWord) -> Option<SpiBits>) -> Vec<String> {
        let word = |word: &SpiWord| {
            let text = of(word)?.text(self.word);
            Some(if word.is_unfinished(self.word) {
                format!("{text}({} bits)", word.clocked.get())
            } else {
                text
            })
        };
        self.words.iter().filter_map(word).collect()
    }

    /// The transfer in one line: `out 9F 00, in FF EF`; how it ended when it was not done.
    #[must_use]
    pub fn line(&self) -> String {
        let sides = [("out", self.side_text(|word| word.mosi)), ("in", self.side_text(|word| word.miso))];
        let told: Vec<String> = sides
            .iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(name, text)| format!("{name} {text}"))
            .collect();
        let line = if told.is_empty() { "no words".to_owned() } else { told.join(", ") };
        match &self.outcome {
            SpiOutcomeOwned::Done => line,
            other => format!("{line}: {}", other.said()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spi::{SpiOrigin, SpiPart};
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    const BYTE: Count<Bit, u8> = Count::new(8);

    fn transfer(word: Count<Bit, u8>, words: Vec<SpiWord>) -> SpiTransferOwned {
        SpiTransferOwned {
            start: Nanos::new(0),
            end: Nanos::new(10),
            word,
            origin: SpiOrigin::Lines,
            part: SpiPart::Whole,
            outcome: SpiOutcomeOwned::Done,
            words: MaxLen::new(words).expect("few"),
        }
    }

    #[test]
    fn a_transfer_is_told_by_the_words_of_each_side() {
        let words = SpiWord::of_bytes(BYTE, &[0x9F, 0], &[0xFF, 0xEF]).expect("whole");
        assert_eq!(transfer(BYTE, words).line(), "out 9F 00, in FF EF");
        let out = SpiWord::of_bytes(BYTE, &[1], &[]).expect("whole");
        assert_eq!(transfer(BYTE, out).line(), "out 01");
        assert_eq!(transfer(BYTE, Vec::new()).line(), "no words");
    }

    #[test]
    fn long_words_are_little_endian_in_bytes() {
        let bits = Count::new(12);
        let words = SpiWord::of_bytes(bits, &[0xBC, 0x0A], &[]).expect("whole");
        assert_eq!(transfer(bits, words).line(), "out ABC");
        assert_eq!(SpiWord::of_bytes(bits, &[1], &[]), Err(BitsError::Uneven));
        assert_eq!(SpiWord::of_bytes(BYTE, &[1], &[1, 2]), Err(BitsError::Uneven));
        assert_eq!(SpiWord::of_bytes(Count::new(33), &[1], &[]), Err(BitsError::Word(Count::new(33))));
        assert_eq!(SpiWord::of_bytes(Count::new(0), &[1], &[]), Err(BitsError::Word(Count::new(0))));
    }

    #[test]
    fn unknown_and_missing_bits_are_named() {
        let word = SpiWord {
            time: None,
            clocked: Count::new(3),
            glitched: false,
            mosi: Some(SpiBits { value: 0xA0, unknown: 0 }),
            miso: Some(SpiBits { value: 0x80, unknown: 0x20 }),
        };
        assert_eq!(transfer(BYTE, vec![word]).line(), "out A0(3 bits), in x0(3 bits)");
    }
}
