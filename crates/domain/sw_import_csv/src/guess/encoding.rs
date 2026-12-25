//! Which encoding the first bytes are in.

use super::{Reason, Sample};
use crate::encoding::{Decoder, Piece};
use crate::split::line_after;
use crate::{CsvError, Encoding, LineNumber};

/// A text has at most one odd character in this many: one that is no text or a control character.
const ODD_SHARE: usize = 10;
/// So many odd characters more are damage, also in a small file.
const ODD_FEW: usize = 4;

/// What the sample is in one encoding.
#[derive(Default)]
struct Seen {
    chars: usize,
    /// Characters of more than one byte in UTF-8
    wide: usize,
    /// Bytes that are no text
    unfit: usize,
    /// Characters no text has, and places that are no text
    odd: usize,
    first_odd: Option<LineNumber>,
}

fn look(sample: Sample<'_>, encoding: Encoding) -> Seen {
    let mut decoder = Decoder::new(encoding);
    let mut seen = Seen::default();
    let (mut ended, mut returned) = (0_u64, false);
    let mut take = |piece: Piece| {
        seen.chars += 1;
        let odd = match piece {
            Piece::Unfit(len) => {
                seen.unfit += len;
                true
            }
            Piece::Char(c) => {
                seen.wide += usize::from(!c.is_ascii());
                ended += u64::from(c == '\r' || (c == '\n' && !returned));
                returned = c == '\r';
                // some programs end a file with 0x1A
                c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{1a}')
            }
        };
        if odd {
            seen.odd += 1;
            seen.first_odd.get_or_insert(line_after(ended));
        }
    };
    for byte in sample.bytes {
        decoder.push(*byte).into_iter().flatten().for_each(&mut take);
    }
    if sample.whole {
        decoder.finish().into_iter().for_each(&mut take);
    }
    seen
}

/// The encoding of `sample` and why. An error where the bytes are no text in it.
pub(super) fn encoding_of(sample: Sample<'_>) -> Result<(Encoding, Reason), CsvError> {
    let (encoding, reason) = by_mark(sample.bytes).or_else(|| by_zeros(sample.bytes)).unwrap_or_else(|| by_bytes(sample));
    let seen = look(sample, encoding);
    match seen.first_odd {
        Some(line) if seen.odd > ODD_FEW + seen.chars / ODD_SHARE => Err(CsvError::NotText { line, encoding }),
        _ => Ok((encoding, with_unfit(reason, seen.unfit))),
    }
}

/// Says how many bytes the encoding has no character for.
fn with_unfit(mut reason: Reason, unfit: usize) -> Reason {
    if unfit > 0 {
        reason.text = format!("{}; {} no character of it", reason.text, are(unfit));
    }
    reason
}

/// `1 byte is`, `3 bytes are`.
fn are(bytes: usize) -> String {
    if bytes == 1 {
        "1 byte is".into()
    } else {
        format!("{bytes} bytes are")
    }
}

fn by_mark(bytes: &[u8]) -> Option<(Encoding, Reason)> {
    let encoding = match bytes {
        [0xEF, 0xBB, 0xBF, ..] => Encoding::Utf8,
        [0xFF, 0xFE, ..] => Encoding::Utf16Le,
        [0xFE, 0xFF, ..] => Encoding::Utf16Be,
        _ => return None,
    };
    Some((encoding, Reason::sure(format!("the file begins with the mark of {encoding}"))))
}

/// UTF-16 without a mark: digits, separators and line ends have a zero in one of their two bytes, always the same one.
fn by_zeros(bytes: &[u8]) -> Option<(Encoding, Reason)> {
    let pairs = bytes.len() / 2;
    let zeros = |at: usize| bytes.iter().skip(at).step_by(2).filter(|byte| **byte == 0).count();
    let (first, second) = (zeros(0), zeros(1));
    let many = |some: usize, others: usize| some * 4 > pairs && some > others * 8;
    let (encoding, count) = if many(second, first) {
        (Encoding::Utf16Le, second)
    } else if many(first, second) {
        (Encoding::Utf16Be, first)
    } else {
        return None;
    };
    Some((
        encoding,
        Reason::likely(format!("{count} of {pairs} characters have a zero byte where {encoding} has one")),
    ))
}

fn by_bytes(sample: Sample<'_>) -> (Encoding, Reason) {
    let unicode = look(sample, Encoding::Utf8);
    let wide = unicode.wide;
    if unicode.unfit == 0 && wide == 0 {
        let text = "every byte is ASCII, which UTF-8 and Windows-1252 read alike";
        let reason = if sample.whole { Reason::sure(text) } else { Reason::likely(text) };
        return (Encoding::Utf8, reason);
    }
    if unicode.unfit == 0 {
        return (Encoding::Utf8, Reason::sure("the bytes are UTF-8 text"));
    }
    // text of another encoding hardly ever forms a character of UTF-8 by chance
    if wide > unicode.odd {
        let reason = Reason::likely(format!("{wide} characters are UTF-8 of more than one byte"));
        return (
            Encoding::Utf8,
            reason.or(Some("Windows-1252, where each of these bytes is a character of its own".into())),
        );
    }
    let reason = Reason::likely(format!("{} no UTF-8, as in files of older programs", are(unicode.unfit)));
    (
        Encoding::Windows1252,
        reason.or(Some("another encoding with one byte a character, of another region".into())),
    )
}
