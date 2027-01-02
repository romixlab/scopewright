//! The words of a file: what stands between white space, whatever pieces the file comes in.

use ww_si::Bytes;

/// Longest word that is kept whole: the letter before a value and a digit for each bit of the widest signal. The rest of a
/// longer one is read over.
const WORD_MAX: Bytes<u32> = Bytes::new(64 << 10);
const _: () = assert!(WORD_MAX.get() > ww_tape::bank::SIGNAL_WIDTH_MAX, "the widest value is one word");

/// A word of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Word<'w> {
    pub(super) bytes: &'w [u8],
    /// It is longer than what is kept of it.
    pub(super) is_long: bool,
    /// The file ends behind it without white space, so more of it may be missing.
    pub(super) is_open: bool,
}

/// Cuts the pieces of a file into words. It holds one piece and one word.
#[derive(Debug, Default)]
pub(super) struct Words {
    piece: Vec<u8>,
    /// How much of the piece is read.
    at: usize,
    /// How much of the file is read before the piece.
    before: Bytes<u64>,
    is_last: bool,
    word: Vec<u8>,
    is_long: bool,
    /// The word was given.
    is_given: bool,
}

impl Words {
    /// The words of a file from the byte `at` on.
    pub(super) fn from(at: Bytes<u64>) -> Self {
        Self { before: at, ..Self::default() }
    }

    /// Takes the next piece of the file, once [Self::next] has no more words; `is_last` where the file ends with it.
    pub(super) fn feed(&mut self, piece: Vec<u8>, is_last: bool) {
        self.before = self.at();
        (self.piece, self.at, self.is_last) = (piece, 0, is_last);
    }

    /// How much of the file is read.
    pub(super) fn at(&self) -> Bytes<u64> {
        Bytes::new(self.before.get().saturating_add(self.at as u64))
    }

    /// The next word; `None` where the piece has no whole one any more.
    pub(super) fn next(&mut self) -> Option<Word<'_>> {
        if core::mem::take(&mut self.is_given) {
            self.word.clear();
            self.is_long = false;
        }
        let rest = self.piece.get(self.at..).unwrap_or_default();
        let blank = if self.word.is_empty() {
            rest.iter().take_while(|byte| is_blank(**byte)).count()
        } else {
            0
        };
        let rest = rest.get(blank..).unwrap_or_default();
        let end = rest.iter().position(|byte| is_blank(*byte));
        let more = rest.get(..end.unwrap_or(rest.len())).unwrap_or_default();
        let room = (WORD_MAX.get() as usize).saturating_sub(self.word.len());
        self.word.extend_from_slice(more.get(..room).unwrap_or(more));
        self.is_long |= more.len() > room;
        self.at += blank + more.len();
        if end.is_none() && (!self.is_last || self.word.is_empty()) {
            return None;
        }
        self.is_given = true;
        Some(Word { bytes: &self.word, is_long: self.is_long, is_open: end.is_none() })
    }
}

fn is_blank(byte: u8) -> bool {
    byte.is_ascii_whitespace() || byte == 0
}

#[cfg(test)]
mod tests {
    use super::{WORD_MAX, Words};
    use ww_si::Bytes;

    /// The words of `file` in pieces of `size` bytes, each with whether it is open.
    fn words(file: &[u8], size: usize) -> Vec<(String, bool)> {
        let mut words = Words::from(Bytes::new(0));
        let mut found = Vec::new();
        let count = file.len().div_ceil(size);
        for (place, piece) in file.chunks(size).enumerate() {
            words.feed(piece.to_vec(), place + 1 == count);
            while let Some(word) = words.next() {
                found.push((String::from_utf8_lossy(word.bytes).into_owned(), word.is_open));
            }
        }
        assert_eq!(words.at().get(), file.len() as u64, "all of it is read");
        found
    }

    #[test]
    fn words_are_the_same_in_pieces_of_any_size() {
        let file = b" #0\r\n\t1! b01 \"\n$end";
        let whole = words(file, file.len());
        let texts: Vec<_> = whole.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(texts, ["#0", "1!", "b01", "\"", "$end"]);
        assert_eq!(whole.iter().map(|(_, is_open)| *is_open).collect::<Vec<_>>(), [false, false, false, false, true]);
        for size in 1..file.len() {
            assert_eq!(words(file, size), whole, "pieces of {size} bytes");
        }
    }

    #[test]
    fn a_word_without_an_end_takes_no_more_memory_than_the_longest() {
        let mut words = Words::from(Bytes::new(0));
        for place in 0..100 {
            words.feed(vec![b'1'; 1000], place == 99);
            if let Some(word) = words.next() {
                assert_eq!((word.bytes.len(), word.is_long, place), (WORD_MAX.get() as usize, true, 99));
            }
        }
        assert!(words.next().is_none(), "it comes once");
    }
}
