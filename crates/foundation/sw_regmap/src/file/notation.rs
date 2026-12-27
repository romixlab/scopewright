//! Addresses, bits and bytes as a datasheet writes them.

use super::error::Why;
use crate::AddressWidth;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Most characters of a wrong text that its error repeats.
const REPEATED_MAX: usize = 32;

/// The beginning of `text`, for an error.
pub(super) fn beginning(text: &str) -> String {
    text.chars().take(REPEATED_MAX).collect()
}

/// The address `text` names: `0x1A`, of one to four digits.
pub(super) fn address(text: &str) -> Result<u16, Why> {
    let text = text.trim();
    let digits = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
    let digits = digits.filter(|digits| (1..=4).contains(&digits.len()));
    digits.and_then(hex).ok_or_else(|| Why::Address(beginning(text)))
}

/// The value of up to four hex digits; `None` for anything else, a sign too.
fn hex(digits: &str) -> Option<u16> {
    let is_hex = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    if is_hex { u16::from_str_radix(digits, 16).ok() } else { None }
}

/// The first and the last address of the stretch `text`: `0x14-0x32`, or one address. They may be the wrong way round.
pub(super) fn stretch(text: &str) -> Result<(u16, u16), Why> {
    let (first, last) = text.split_once('-').unwrap_or((text, text));
    Ok((address(first)?, address(last)?))
}

/// The highest and the lowest bit `text` names: `15:12`, or `3` for one bit.
pub(super) fn bits(text: &str) -> Result<(u8, u8), Why> {
    let (high, low) = text.split_once(':').unwrap_or((text, text));
    match (bit(high), bit(low)) {
        (Some(high), Some(low)) if low <= high => Ok((high, low)),
        _ => Err(Why::Bits(beginning(text))),
    }
}

fn bit(text: &str) -> Option<u8> {
    let text = text.trim();
    let is_decimal = text.bytes().all(|digit| digit.is_ascii_digit());
    if is_decimal { text.parse().ok() } else { None }
}

/// The bytes `text` names, each as two hex digits: `3E 01`. An empty text is no bytes.
pub(super) fn bytes(text: &str) -> Result<Vec<u8>, Why> {
    let byte = |pair: &str| {
        if pair.len() == 2 {
            hex(pair).and_then(|value| u8::try_from(value).ok())
        } else {
            None
        }
    };
    let bytes = text.split_whitespace().map(byte).collect::<Option<_>>();
    bytes.ok_or_else(|| Why::Bytes(beginning(text)))
}

/// `address` as [address] reads it, with as many digits as every address of `width` has.
pub(super) fn address_text(address: u16, width: AddressWidth) -> String {
    match width {
        AddressWidth::One => format!("0x{address:02X}"),
        AddressWidth::Two => format!("0x{address:04X}"),
    }
}

/// The stretch from `first` to `last` as [stretch] reads it.
pub(super) fn stretch_text((first, last): (u16, u16), width: AddressWidth) -> String {
    if first == last {
        return address_text(first, width);
    }
    format!("{}-{}", address_text(first, width), address_text(last, width))
}

/// The bits from `high` down to `low` as [bits] reads them.
pub(super) fn bits_text(high: u8, low: u8) -> String {
    if high == low { format!("{high}") } else { format!("{high}:{low}") }
}

/// `bytes` as [bytes] reads them.
pub(super) fn bytes_text(bytes: impl IntoIterator<Item = u8>) -> String {
    let pairs: Vec<String> = bytes.into_iter().map(|byte| format!("{byte:02X}")).collect();
    pairs.join(" ")
}
