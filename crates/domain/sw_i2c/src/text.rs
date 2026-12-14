//! I2C addresses, bytes and lengths as a person types and reads them: `0x50`, `01 A0 FF`, `2`.
//!
//! An address of one or two hex digits is a 7-bit one, of three digits a 10-bit one: `0x50` and `0x050` are two
//! addresses. Bytes are hex, each token one byte or an even run of digits: `01 a0`, `0x01,0xA0` and `01a0` read the same.

use core::fmt;
use ww_i2c::I2cAddress;
use ww_si::Bytes;

/// Why a text is no address, bytes or length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextError {
    /// Nothing was typed.
    Empty,
    /// A character that is no hex digit.
    NotHex(char),
    /// An address of four or more digits.
    AddressTooLong,
    /// A 7-bit address above `0x7F`.
    SevenBitTooHigh,
    /// A 10-bit address above `0x3FF`.
    TenBitTooHigh,
    /// A token with an odd number of digits beyond one.
    OddDigits,
    /// More bytes than the transaction takes.
    TooManyBytes {
        /// The most it takes.
        max: usize,
    },
    /// A length that is no decimal number from 1 to the most a read takes.
    BadLength {
        /// The most a read takes.
        max: Bytes<u16>,
    },
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("nothing typed"),
            Self::NotHex(c) => write!(f, "'{c}' is no hex digit"),
            Self::AddressTooLong => f.write_str("an address has 1 or 2 hex digits (7-bit) or 3 (10-bit)"),
            Self::SevenBitTooHigh => f.write_str("a 7-bit address is at most 0x7F; write 3 digits for a 10-bit one"),
            Self::TenBitTooHigh => f.write_str("a 10-bit address is at most 0x3FF"),
            Self::OddDigits => f.write_str("a run of hex digits needs 2 per byte"),
            Self::TooManyBytes { max } => write!(f, "at most {max} bytes"),
            Self::BadLength { max } => write!(f, "a length is a number of bytes from 1 to {}", max.get()),
        }
    }
}

impl core::error::Error for TextError {}

/// `text` without a leading `0x` or `0X`.
fn without_prefix(text: &str) -> &str {
    text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text)
}

/// The value of the hex digits of `digits`.
fn hex_value(digits: &str) -> Result<u16, TextError> {
    digits.chars().try_fold(0u16, |value, c| {
        let digit = c.to_digit(16).ok_or(TextError::NotHex(c))?;
        Ok((value << 4) | u16::try_from(digit).expect("a hex digit is below 16"))
    })
}

/// The address `text` names: `0x50` a 7-bit one, `0x050` a 10-bit one.
///
/// # Errors
///
/// [TextError] for a text that is no address.
pub fn parse_address(text: &str) -> Result<I2cAddress, TextError> {
    let digits = without_prefix(text.trim());
    let value = match digits.len() {
        0 => return Err(TextError::Empty),
        1..=3 => hex_value(digits)?,
        _ => return Err(TextError::AddressTooLong),
    };
    if digits.len() == 3 {
        return I2cAddress::ten(value).ok_or(TextError::TenBitTooHigh);
    }
    u8::try_from(value).ok().and_then(I2cAddress::seven).ok_or(TextError::SevenBitTooHigh)
}

/// `addr` as [parse_address] reads it back: `0x50`, `0x050`.
pub fn address_text(addr: I2cAddress) -> String {
    match addr {
        I2cAddress::Seven(seven) => format!("0x{:02X}", seven.value()),
        I2cAddress::Ten(ten) => format!("0x{:03X}", ten.value()),
    }
}

/// The bytes `text` names, at most `max`; an empty text is no bytes.
///
/// # Errors
///
/// [TextError] for a text that is no bytes, or more than `max` of them.
pub fn parse_bytes(text: &str, max: usize) -> Result<Vec<u8>, TextError> {
    let mut bytes = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || c == ',').filter(|token| !token.is_empty()) {
        let digits = without_prefix(token);
        if digits.is_empty() {
            return Err(TextError::Empty);
        }
        if digits.len() > 1 && digits.len() % 2 == 1 {
            return Err(TextError::OddDigits);
        }
        let pairs = digits.as_bytes().chunks(2).map(|pair| core::str::from_utf8(pair).unwrap_or_default());
        for pair in pairs {
            if bytes.len() == max {
                return Err(TextError::TooManyBytes { max });
            }
            bytes.push(u8::try_from(hex_value(pair)?).expect("two hex digits fit a byte"));
        }
    }
    Ok(bytes)
}

/// `bytes` as [parse_bytes] reads them back: `01 A0 FF`.
pub fn bytes_text(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 3);
    for (at, byte) in bytes.iter().enumerate() {
        if at > 0 {
            text.push(' ');
        }
        text.push_str(&format!("{byte:02X}"));
    }
    text
}

/// The length `text` names, a decimal number of bytes from 1 to `max`.
///
/// # Errors
///
/// [TextError::BadLength] for anything else.
pub fn parse_len(text: &str, max: Bytes<u16>) -> Result<Bytes<u16>, TextError> {
    let len = text.trim().parse::<u16>().map_err(|_not_a_number| TextError::BadLength { max })?;
    if len == 0 || len > max.get() {
        return Err(TextError::BadLength { max });
    }
    Ok(Bytes::new(len))
}

#[cfg(test)]
mod tests {
    use super::{TextError, address_text, bytes_text, parse_address, parse_bytes, parse_len};
    use ww_i2c::I2cAddress;
    use ww_si::Bytes;

    #[test]
    fn the_digits_of_an_address_tell_7_bit_from_10_bit() {
        assert_eq!(parse_address("0x50"), Ok(I2cAddress::seven(0x50).expect("7-bit")));
        assert_eq!(parse_address(" 50 "), Ok(I2cAddress::seven(0x50).expect("7-bit")));
        assert_eq!(parse_address("0X050"), Ok(I2cAddress::ten(0x50).expect("10-bit")));
        assert_eq!(parse_address("0x80"), Err(TextError::SevenBitTooHigh));
        assert_eq!(parse_address("0x400"), Err(TextError::TenBitTooHigh));
        assert_eq!(parse_address("0x1000"), Err(TextError::AddressTooLong));
        assert_eq!(parse_address("0x5g"), Err(TextError::NotHex('g')));
        assert_eq!(parse_address(""), Err(TextError::Empty));
    }

    #[test]
    fn an_address_reads_back_as_written() {
        for text in ["0x00", "0x50", "0x7F", "0x050", "0x3FF"] {
            assert_eq!(address_text(parse_address(text).expect("an address")), text);
        }
    }

    #[test]
    fn bytes_read_in_any_spacing() {
        let read = [0x01, 0xA0, 0xFF];
        assert_eq!(parse_bytes("01 a0 ff", 8), Ok(read.to_vec()));
        assert_eq!(parse_bytes("0x01,0xA0, 0xff", 8), Ok(read.to_vec()));
        assert_eq!(parse_bytes("01a0ff", 8), Ok(read.to_vec()));
        assert_eq!(parse_bytes("1 a", 8), Ok(vec![0x01, 0x0A]));
        assert_eq!(parse_bytes("  ", 8), Ok(Vec::new()));
        assert_eq!(parse_bytes("01a", 8), Err(TextError::OddDigits));
        assert_eq!(parse_bytes("0x", 8), Err(TextError::Empty));
        assert_eq!(parse_bytes("01 02 03", 2), Err(TextError::TooManyBytes { max: 2 }));
        assert_eq!(bytes_text(&read), "01 A0 FF");
    }

    #[test]
    fn a_length_is_a_count_of_bytes_within_the_limit() {
        let max = Bytes::new(512);
        assert_eq!(parse_len(" 2 ", max), Ok(Bytes::new(2)));
        assert_eq!(parse_len("0", max), Err(TextError::BadLength { max }));
        assert_eq!(parse_len("513", max), Err(TextError::BadLength { max }));
        assert_eq!(parse_len("0x2", max), Err(TextError::BadLength { max }));
    }
}
