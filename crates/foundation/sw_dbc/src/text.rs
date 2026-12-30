//! The characters of a DBC file, and its names as items hold them.

use alloc::borrow::{Cow, ToOwned as _};
use alloc::string::String;
use sw_items::can::CAN_NAME_MAX;

/// The characters of `bytes`: UTF-8 where they are that, else Windows-1252, which has one for each byte.
pub(crate) fn text_of(bytes: &[u8]) -> Cow<'_, str> {
    match core::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(bytes.iter().map(|byte| character(*byte)).collect()),
    }
}

/// The character of `byte` in Windows-1252: that of Latin-1, but for the bytes from 0x80 to 0x9F.
fn character(byte: u8) -> char {
    /// The characters from 0x80 on. A byte that has none stands for itself.
    const FROM_80: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•',
        '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
    ];
    let special = byte.checked_sub(0x80).and_then(|at| FROM_80.get(usize::from(at)));
    special.copied().unwrap_or(char::from(byte))
}

/// `name`, cut to the longest an item holds.
pub(crate) fn name_of(name: &str) -> String {
    name.get(..name.floor_char_boundary(CAN_NAME_MAX)).unwrap_or_default().to_owned()
}
