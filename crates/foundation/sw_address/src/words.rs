//! Texts and numbers as a link writes them: percent-encoded UTF-8, and hex digits of a fixed count.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use sw_api_types::is_hidden;

/// `text` without characters that are not seen, cut to `max` bytes between two characters.
pub(crate) fn cut(text: &str, max: usize) -> String {
    let mut kept = String::new();
    for c in text.chars().filter(|c| is_seen(*c)) {
        if kept.len() + c.len_utf8() > max {
            break;
        }
        kept.push(c);
    }
    kept
}

/// Whether a person sees `c` as it is.
pub(crate) fn is_seen(c: char) -> bool {
    !c.is_control() && !is_hidden(c)
}

/// Writes `text` percent-encoded; letters, digits and `-._~/:` stay as they are.
pub(crate) fn encode(f: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            write!(f, "{}", char::from(byte))?;
        } else {
            write!(f, "%{byte:02X}")?;
        }
    }
    Ok(())
}

/// The text that `coded` is percent-encoded; `None` for a broken code, for bytes that are no UTF-8, for a character that is
/// not seen, and past `max` bytes.
pub(crate) fn decode(coded: &str, max: usize) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = coded.bytes();
    while let Some(byte) = rest.next() {
        if bytes.len() == max {
            return None;
        }
        bytes.push(if byte == b'%' {
            (digit(rest.next()?)? << 4) | digit(rest.next()?)?
        } else {
            byte
        });
    }
    String::from_utf8(bytes).ok().filter(|text| text.chars().all(is_seen))
}

/// The value of a hex digit.
fn digit(byte: u8) -> Option<u8> {
    let value = char::from(byte).to_digit(16)?;
    u8::try_from(value).ok()
}

/// 16 bytes from exactly 32 hex digits.
pub(crate) fn id(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u128::from_str_radix(text, 16).ok().map(u128::to_be_bytes)
}

/// A number from exactly 16 hex digits.
pub(crate) fn key(text: &str) -> Option<u64> {
    if text.len() != 16 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(text, 16).ok()
}
