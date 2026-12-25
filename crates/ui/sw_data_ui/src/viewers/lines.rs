//! A part of a text cut into its lines.
//!
//! A text may be longer than memory, and where its lines begin is known only by reading it. So it is shown part by
//! part: a line belongs to the part its first byte is in, whichever part it ends in.

use super::words::{push_utf8, visible};
use core::ops::Range;
use ww_si::units::{Char, Chunk, Line};
use ww_si::{Bytes, Count, Index};

/// How long a part is.
pub(super) const PART_BYTES: Bytes<u64> = Bytes::new(512 << 10);
/// How much of a line is kept. The rest of a longer one shows in the bytes of the file alone.
pub(super) const LINE_BYTES_MAX: Bytes<u64> = Bytes::new(64 << 10);
/// How many characters of a line are laid out at once: more than a wide tile shows.
const CHARS_SHOWN_MAX: Count<Char, u32> = Count::new(500);

/// Where the bytes of the part `part` are read from, and how many: its own, the byte before them, which says whether a
/// line begins with the part, and the rest of the last line.
pub(super) fn range_of(part: Index<Chunk, u64>) -> (Bytes<u64>, Bytes<u32>) {
    let from = part.get().saturating_mul(PART_BYTES.get());
    let most = PART_BYTES.get() + LINE_BYTES_MAX.get() + 1;
    (Bytes::new(from.saturating_sub(1)), Bytes::new(most as u32))
}

/// A line of a [Part].
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    at: Range<usize>,
    /// It is longer than what is kept of it.
    is_cut: bool,
}

/// A part of a text.
#[derive(Debug)]
pub(super) struct Part {
    /// Which one.
    pub(super) at: Index<Chunk, u64>,
    /// Some bytes are no UTF-8; they stand as `\x{e9}`.
    pub(super) has_other_bytes: bool,
    /// No line begins in it: what it shows is the rest of one that began in a part before.
    pub(super) goes_on: bool,
    text: String,
    lines: Vec<Kept>,
}

impl Part {
    /// The part `at` in `bytes`, which were read from where [range_of] says.
    pub(super) fn of(at: Index<Chunk, u64>, bytes: &[u8]) -> Self {
        let own_from = usize::from(at.get() > 0);
        let own_to = own_from + PART_BYTES.get() as usize;
        let begun = if own_from == 0 {
            Some(0)
        } else {
            next_line(bytes, 0).filter(|start| *start < own_to.min(bytes.len()))
        };
        let mut part = Self {
            at,
            has_other_bytes: false,
            goes_on: begun.is_none(),
            text: String::new(),
            lines: Vec::new(),
        };
        let mut next = Some(begun.unwrap_or(own_from));
        while let Some(start) = next.filter(|start| *start < own_to.min(bytes.len())) {
            next = next_line(bytes, start);
            let end = next.map_or(bytes.len(), |next| next - 1);
            let kept_end = end.min(start + LINE_BYTES_MAX.get() as usize);
            let line = bytes.get(start..kept_end).unwrap_or_default();
            part.push(line, kept_end < end);
        }
        part
    }

    fn push(&mut self, line: &[u8], is_cut: bool) {
        let line = if is_cut || self.goes_on { whole_characters(line) } else { line };
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let start = self.text.len();
        self.has_other_bytes |= push_utf8(&mut self.text, line);
        self.lines.push(Kept { at: start..self.text.len(), is_cut });
    }

    /// How many lines begin in it.
    pub(super) fn total(&self) -> Count<Line, u64> {
        Count::new(self.lines.len() as u64)
    }

    /// The line `line` of this part from its character `aside` on, as it is shown: odd characters written out, `…`
    /// where it goes on to either side, and a word where the rest of it was not kept.
    pub(super) fn shown(&self, line: Index<Line, u64>, aside: Count<Char, u32>) -> String {
        let Some(kept) = usize::try_from(line.get()).ok().and_then(|line| self.lines.get(line)) else {
            return String::new();
        };
        let mut chars = self.text.get(kept.at.clone()).unwrap_or_default().chars();
        let skipped = chars.by_ref().take(aside.get() as usize).count();
        let mut shown = visible(&chars.by_ref().take(CHARS_SHOWN_MAX.get() as usize).collect::<String>());
        if skipped > 0 {
            shown.insert(0, '…');
        }
        if chars.next().is_some() {
            shown.push('…');
        } else if kept.is_cut {
            shown.push_str("… (cut here: a line of more than 64 KiB)");
        }
        shown
    }
}

/// Where the line after the first line end from `from` on begins.
fn next_line(bytes: &[u8], from: usize) -> Option<usize> {
    let end = bytes.get(from..)?.iter().position(|byte| *byte == b'\n')?;
    Some(from + end + 1)
}

/// `line` without the pieces of a character that a cut in the middle of it left at its ends.
fn whole_characters(line: &[u8]) -> &[u8] {
    /// The most bytes that follow the first of a character.
    const FOLLOWING_MAX: usize = 3;
    let follows = |byte: &u8| byte & 0xc0 == 0x80;
    let before = line.iter().take(FOLLOWING_MAX).take_while(|byte| follows(byte)).count();
    let line = line.get(before..).unwrap_or_default();
    let after = line.iter().rev().take(FOLLOWING_MAX).take_while(|byte| follows(byte)).count();
    let lead = line.len().saturating_sub(after + 1);
    let is_whole = line.get(lead..).is_none_or(|last| core::str::from_utf8(last).is_ok());
    if is_whole { line } else { line.get(..lead).unwrap_or_default() }
}

/// The encoding that the first bytes of a text name, where it is another than UTF-8.
pub(super) fn other_encoding(start: &[u8]) -> Option<&'static str> {
    match start {
        [0xff, 0xfe, 0, 0, ..] | [0, 0, 0xfe, 0xff, ..] => Some("UTF-32"),
        [0xff, 0xfe, ..] | [0xfe, 0xff, ..] => Some("UTF-16"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The part `at` of `text`, read as a file gives it.
    fn part(text: &[u8], at: u64) -> Part {
        let (from, most) = range_of(Index::new(at));
        let rest = text.get(from.get() as usize..).unwrap_or_default();
        Part::of(Index::new(at), rest.get(..most.get() as usize).unwrap_or(rest))
    }

    fn all(part: &Part) -> Vec<String> {
        (0..part.total().get()).map(|line| part.shown(Index::new(line), Count::new(0))).collect()
    }

    #[test]
    fn each_line_is_in_one_part_whole() {
        let text: String = (0..60_000).map(|number| format!("line {number} höhe\n")).collect();
        let parts = (text.len() as u64).div_ceil(PART_BYTES.get());
        assert!(parts > 1, "more than one part");
        let lines: Vec<String> = (0..parts).flat_map(|at| all(&part(text.as_bytes(), at))).collect();
        let wanted: Vec<&str> = text.lines().collect();
        assert_eq!(lines, wanted);
    }

    #[test]
    fn a_line_that_begins_with_a_part_is_not_lost() {
        let mut text = vec![b'x'; PART_BYTES.get() as usize - 1];
        text.extend(b"\nsecond\n");
        assert_eq!(part(&text, 0).total(), Count::new(1));
        assert_eq!(all(&part(&text, 1)), ["second"]);
    }

    #[test]
    fn a_long_line_is_cut_and_says_so() {
        let mut text = "é".repeat(LINE_BYTES_MAX.get() as usize).into_bytes();
        text.extend(b"\nnext\n");
        let part = part(&text, 0);
        assert!(part.shown(Index::new(0), Count::new(0)).ends_with('…'));
        let end = part.shown(Index::new(0), Count::new(LINE_BYTES_MAX.get() as u32 / 2 - 3));
        assert_eq!(end, "…ééé… (cut here: a line of more than 64 KiB)");
        assert_eq!(part.shown(Index::new(1), Count::new(0)), "next");
        assert!(!part.has_other_bytes, "no character is cut in two");
    }

    #[test]
    fn a_part_inside_one_line_shows_it_going_on() {
        let text = vec![b'x'; 3 * PART_BYTES.get() as usize];
        let middle = part(&text, 1);
        assert!(middle.goes_on);
        assert_eq!(middle.total(), Count::new(1));
    }

    #[test]
    fn a_last_part_that_holds_only_the_end_of_a_line_shows_it() {
        for end in ["", "\n"] {
            let mut text = format!("{}\n", "a".repeat(99)).repeat(5_242);
            text.push_str(&"b".repeat(200));
            text.push_str(end);
            let last = part(text.as_bytes(), 1);
            assert!(last.goes_on);
            assert_eq!(all(&last), ["b".repeat(text.len() - end.len() - PART_BYTES.get() as usize)]);
        }
    }

    #[test]
    fn odd_characters_and_other_bytes_are_written_out() {
        let part = part(b"a\xe2\x80\xaeb\r\ncaf\xe9\tx", 0);
        assert_eq!(all(&part), [r"a\u{202e}b", r"caf\x{e9}    x"]);
        assert!(part.has_other_bytes);
    }

    #[test]
    fn other_encodings_are_named() {
        assert_eq!(other_encoding(b"\xff\xfea\0"), Some("UTF-16"));
        assert_eq!(other_encoding(b"\xff\xfe\0\0"), Some("UTF-32"));
        assert_eq!(other_encoding(b"\xef\xbb\xbfa"), None);
    }
}
