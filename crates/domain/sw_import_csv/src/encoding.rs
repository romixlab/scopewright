//! Bytes into characters, whatever the pieces they come in.

use exact_units::Bytes;

use crate::{Encoding, LineNumber};

/// Stands in a text for bytes that are none.
pub(crate) const UNFIT: char = char::REPLACEMENT_CHARACTER;

/// The mark a file in Unicode may begin with. It is no part of the text.
const MARK: char = '\u{feff}';

/// The characters of Windows-1252 from 0x80 to 0x9F; None for the five bytes it leaves open.
const WINDOWS_1252: [Option<char>; 32] = [
    Some('€'),
    None,
    Some('‚'),
    Some('ƒ'),
    Some('„'),
    Some('…'),
    Some('†'),
    Some('‡'),
    Some('ˆ'),
    Some('‰'),
    Some('Š'),
    Some('‹'),
    Some('Œ'),
    None,
    Some('Ž'),
    None,
    None,
    Some('‘'),
    Some('’'),
    Some('“'),
    Some('”'),
    Some('•'),
    Some('–'),
    Some('—'),
    Some('˜'),
    Some('™'),
    Some('š'),
    Some('›'),
    Some('œ'),
    None,
    Some('ž'),
    Some('Ÿ'),
];

/// Bytes that are no text in the encoding chosen. In the text [UNFIT] stands in their place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Unfit {
    pub(crate) bytes: Bytes<u64>,
    /// The line of the first
    pub(crate) first: Option<LineNumber>,
}

/// What bytes turn out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Piece {
    Char(char),
    /// This many bytes that are no text.
    Unfit(usize),
}

/// Takes bytes one at a time, so a cut between two never matters.
#[derive(Debug, Clone)]
pub(crate) struct Decoder {
    encoding: Encoding,
    /// The bytes of a character begun, `len` of them
    held: [u8; 4],
    len: usize,
    /// Whether the text began, so a mark is a character
    begun: bool,
}

impl Decoder {
    pub(crate) fn new(encoding: Encoding) -> Self {
        // a mark of Windows-1252 does not exist
        let begun = encoding == Encoding::Windows1252;
        Self { encoding, held: [0; 4], len: 0, begun }
    }

    /// What the next byte completes: a character begun before that it breaks off, and what it is itself.
    pub(crate) fn push(&mut self, byte: u8) -> [Option<Piece>; 2] {
        let pieces = match self.encoding {
            Encoding::Windows1252 => [Some(windows_1252(byte)), None],
            Encoding::Utf8 if self.len == 0 && byte.is_ascii() => [Some(Piece::Char(char::from(byte))), None],
            _ => {
                if let Some(free) = self.held.get_mut(self.len) {
                    *free = byte;
                    self.len += 1;
                }
                [self.next(), self.next()]
            }
        };
        if !self.begun && pieces != [None; 2] {
            self.begun = true;
            if pieces == [Some(Piece::Char(MARK)), None] {
                return [None; 2];
            }
        }
        pieces
    }

    /// What is left of a character the file ends in.
    pub(crate) fn finish(&mut self) -> Option<Piece> {
        let len = std::mem::take(&mut self.len);
        (len > 0).then_some(Piece::Unfit(len))
    }

    /// The first piece of what is held; None while more bytes decide.
    fn next(&mut self) -> Option<Piece> {
        let (piece, len) = match self.encoding {
            Encoding::Utf16Le => self.utf_16(u16::from_le_bytes),
            Encoding::Utf16Be => self.utf_16(u16::from_be_bytes),
            Encoding::Utf8 | Encoding::Windows1252 => self.utf_8(),
        }?;
        self.held.copy_within(len.., 0);
        self.len -= len;
        Some(piece)
    }

    fn utf_8(&self) -> Option<(Piece, usize)> {
        match std::str::from_utf8(self.held.get(..self.len)?) {
            Ok(text) => text.chars().next().map(|c| (Piece::Char(c), c.len_utf8())),
            Err(e) => e.error_len().map(|len| (Piece::Unfit(len), len)),
        }
    }

    fn utf_16(&self, unit: fn([u8; 2]) -> u16) -> Option<(Piece, usize)> {
        let [a, b, c, d] = self.held;
        let (first, second) = (unit([a, b]), unit([c, d]));
        let begins_pair = (0xD800..0xDC00).contains(&first);
        let units = match self.len {
            2 if !begins_pair => [first].into_iter().chain(None),
            4 => [first].into_iter().chain(Some(second)),
            _ => return None,
        };
        Some(match char::decode_utf16(units).next()? {
            Ok(c) => (Piece::Char(c), c.len_utf16() * 2),
            Err(_half_a_pair) => (Piece::Unfit(2), 2),
        })
    }
}

fn windows_1252(byte: u8) -> Piece {
    match byte {
        0x80..=0x9F => {
            let named = WINDOWS_1252.get(usize::from(byte - 0x80)).copied().flatten();
            named.map_or(Piece::Unfit(1), Piece::Char)
        }
        // the rest are the first characters of Unicode
        _ => Piece::Char(char::from(byte)),
    }
}
