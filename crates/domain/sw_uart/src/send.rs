//! What the terminal sends: typed text with a line ending, or bytes written in hex, cut into the items of the `tx`
//! sink.

use core::fmt;
use ww_si::units::Char;
use ww_si::{Bytes, Count};
use ww_uart::UART_TX_MAX;

/// Most bytes one send may hold.
pub const SEND_MAX: Bytes<u32> = Bytes::new(64 * 1_024);

/// Most bytes of typed text: hex with its spaces and prefixes takes up to four times the bytes it stands for.
pub const TEXT_MAX: Bytes<u32> = Bytes::new(4 * 64 * 1_024);

/// What ends each typed line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum LineEnding {
    /// Nothing: the text as typed.
    None,
    /// LF, `\n`.
    #[default]
    Lf,
    /// CR, `\r`.
    Cr,
    /// CR LF, `\r\n`.
    CrLf,
}

impl LineEnding {
    /// Every line ending, in the order the terminal lists them.
    pub const ALL: [Self; 4] = [Self::None, Self::Lf, Self::Cr, Self::CrLf];

    /// The bytes it adds.
    #[must_use]
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::None => b"",
            Self::Lf => b"\n",
            Self::Cr => b"\r",
            Self::CrLf => b"\r\n",
        }
    }

    /// Its short name: "CR LF".
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Lf => "LF",
            Self::Cr => "CR",
            Self::CrLf => "CR LF",
        }
    }
}

/// How the typed text becomes bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Encoding {
    /// The text as UTF-8, with the line ending after it.
    #[default]
    Text,
    /// Bytes written in hex (`01 a0 ff`, `0x01,0xa0`, `01a0ff`), exactly those.
    Hex,
}

/// Why typed text gives no bytes to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    /// A character that is no hex digit, at this character of the text.
    NotHex(Count<Char, u32>),
    /// A run of hex digits of odd length, starting at this character: the last byte misses a digit.
    OddDigits(Count<Char, u32>),
    /// More than [SEND_MAX], or more than [TEXT_MAX] of text.
    TooLong,
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotHex(at) => write!(f, "character {} is no hex digit", at.get() + 1),
            Self::OddDigits(at) => write!(f, "the hex digits from character {} are an odd count", at.get() + 1),
            Self::TooLong => write!(f, "more than the {SEND_MAX} one send may hold"),
        }
    }
}

impl std::error::Error for SendError {}

/// The bytes `text` stands for.
///
/// # Errors
///
/// [SendError] for hex that doesn't parse and for more than [SEND_MAX].
pub fn encode(text: &str, encoding: Encoding, ending: LineEnding) -> Result<Vec<u8>, SendError> {
    if !within(text.len(), TEXT_MAX) {
        return Err(SendError::TooLong);
    }
    let bytes = match encoding {
        Encoding::Text => [text.as_bytes(), ending.bytes()].concat(),
        Encoding::Hex => hex(text)?,
    };
    if !within(bytes.len(), SEND_MAX) {
        return Err(SendError::TooLong);
    }
    Ok(bytes)
}

/// `bytes` cut into the items of the `tx` sink, each at most [UART_TX_MAX].
pub fn items(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes.chunks(usize::from(UART_TX_MAX.get()))
}

/// The bytes of hex text: tokens split by spaces or commas, each an optional `0x` and an even run of digits.
fn hex(text: &str) -> Result<Vec<u8>, SendError> {
    let mut bytes = Vec::new();
    let mut at = 0;
    for token in text.split(|ch: char| ch.is_whitespace() || ch == ',') {
        token_bytes(token, at, &mut bytes)?;
        at += token.chars().count() + 1;
    }
    Ok(bytes)
}

/// Adds the bytes of one hex `token`, which starts at character `at` of the text, to `bytes`.
fn token_bytes(token: &str, at: usize, bytes: &mut Vec<u8>) -> Result<(), SendError> {
    let (digits, prefix) = match token.strip_prefix("0x").or_else(|| token.strip_prefix("0X")) {
        Some(digits) => (digits, 2),
        None => (token, 0),
    };
    let mut nibbles = Vec::with_capacity(digits.len());
    for (nth, ch) in digits.chars().enumerate() {
        let digit = ch.to_digit(16).ok_or_else(|| SendError::NotHex(char_at(at + prefix + nth)))?;
        nibbles.push(u8::try_from(digit).expect("a hex digit is below 16"));
    }
    if nibbles.len() % 2 != 0 {
        return Err(SendError::OddDigits(char_at(at)));
    }
    bytes.extend(nibbles.chunks_exact(2).map(|pair| pair.iter().fold(0, |byte, digit| byte << 4 | digit)));
    Ok(())
}

/// Character `at` of text no longer than [TEXT_MAX].
fn char_at(at: usize) -> Count<Char, u32> {
    Count::new(u32::try_from(at).expect("the text was checked to be no longer than TEXT_MAX"))
}

/// Whether `len` bytes are within `max`.
fn within(len: usize, max: Bytes<u32>) -> bool {
    u32::try_from(len).is_ok_and(|len| len <= max.get())
}

#[cfg(test)]
mod tests {
    use super::{Encoding, LineEnding, SEND_MAX, SendError, encode, items};
    use ww_si::Count;
    use ww_uart::UART_TX_MAX;

    #[test]
    fn text_with_ending() {
        assert_eq!(encode("AT", Encoding::Text, LineEnding::CrLf), Ok(b"AT\r\n".to_vec()));
        assert_eq!(encode("µ", Encoding::Text, LineEnding::None), Ok("µ".as_bytes().to_vec()));
    }

    #[test]
    fn hex_forms() {
        let bytes = [0x01, 0xa0, 0xff, 0xde, 0xad];
        for text in ["01 a0 FF dead", "0x01,0xa0, 0xff 0xdead", " 01a0ffdead "] {
            assert_eq!(encode(text, Encoding::Hex, LineEnding::CrLf), Ok(bytes.to_vec()), "{text}");
        }
        assert_eq!(encode("01 g2", Encoding::Hex, LineEnding::None), Err(SendError::NotHex(Count::new(3))));
        assert_eq!(encode("01 abc", Encoding::Hex, LineEnding::None), Err(SendError::OddDigits(Count::new(3))));
    }

    #[test]
    fn bounded_and_cut() {
        let long = "a".repeat(usize::try_from(SEND_MAX.get()).expect("fits"));
        assert_eq!(encode(&long, Encoding::Text, LineEnding::Lf), Err(SendError::TooLong));
        let item = usize::from(UART_TX_MAX.get());
        let sizes: Vec<usize> = items(&vec![0; item * 2 + 3]).map(<[u8]>::len).collect();
        assert_eq!(sizes, [item, item, 3]);
    }
}
