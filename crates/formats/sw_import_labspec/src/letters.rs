//! Which code page the letters of a file speak for.
//!
//! The same bytes are letters in either page, but only in the right one do they make words: `C1 E5 E7` is `Без` in
//! Windows-1251 and `Áåç` in Windows-1252. A Cyrillic word is letters above ASCII only. A Western European one has one or two
//! of them among plain letters, as `Größe` does. So a text rarely looks like a word in both.

use exact_units::Count;

use crate::CodePage;

exact_units::unit! {
    /// A count of words.
    pub struct Word = "word", base;
}

/// The least letters that make a word. Two may be a unit: `нм`.
const WORD_MIN: usize = 3;
/// The most letters above ASCII that follow each other in a Western European word: `Größe`, `créée`.
const ACCENTS_MAX: usize = 2;
/// How many times the words of the other page those of a page must be, to speak for it.
const CLEARLY: u64 = 3;
/// The most letters kept of an example.
const EXAMPLE_MAX: usize = 32;
/// The most characters read of a file's name.
const NAME_MAX: usize = 1024;
/// The vowels of the Cyrillic alphabets the page is used for, as small letters.
const VOWELS: &str = "аеёиоуыэюяіїє";

/// The words of texts, read in one code page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Words {
    /// How many there are.
    pub count: Count<Word, u64>,
    /// The first of them, at most 32 letters.
    pub example: Option<String>,
}

impl Words {
    fn add(&mut self, word: &str) {
        self.count = Count::new(self.count.get().saturating_add(1));
        self.example.get_or_insert_with(|| word.chars().take(EXAMPLE_MAX).collect());
    }
}

/// What the letters above ASCII make in either code page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Letters {
    /// The words in Windows-1251.
    pub cyrillic: Words,
    /// The words in Windows-1252 that have a letter with an accent.
    pub western: Words,
}

impl Letters {
    /// Takes in a text of the file.
    pub(crate) fn text(&mut self, bytes: &[u8]) {
        if !bytes.is_ascii() {
            self.cyrillic(&CodePage::Windows1251.text(bytes));
            self.western(&CodePage::Windows1252.text(bytes));
        }
    }

    /// These letters and those of the file's `name`, which is no text of the file: its characters are known.
    #[must_use]
    pub fn with_name(mut self, name: &str) -> Self {
        let name: String = name.chars().take(NAME_MAX).collect();
        self.cyrillic(&name);
        self.western(&name);
        self
    }

    /// The code page the words speak for; `None` where there are too few, or some for each.
    pub fn page(&self) -> Option<CodePage> {
        let (cyrillic, western) = (self.cyrillic.count.get(), self.western.count.get());
        let is_clear = |own: u64, other: u64| own > 0 && own >= other.saturating_mul(CLEARLY);
        if is_clear(cyrillic, western) {
            Some(CodePage::Windows1251)
        } else if is_clear(western, cyrillic) {
            Some(CodePage::Windows1252)
        } else {
            None
        }
    }

    /// The words that `page` makes.
    pub fn words(&self, page: CodePage) -> &Words {
        match page {
            CodePage::Windows1251 => &self.cyrillic,
            CodePage::Windows1252 => &self.western,
        }
    }

    fn cyrillic(&mut self, text: &str) {
        let runs = text.split(|c: char| !is_cyrillic(c));
        runs.filter(|run| is_cyrillic_word(run)).for_each(|word| self.cyrillic.add(word));
    }

    fn western(&mut self, text: &str) {
        let runs = text.split(|c: char| !(c.is_ascii_alphabetic() || is_accented(c)));
        runs.filter(|run| is_western_word(run)).for_each(|word| self.western.add(word));
    }
}

fn is_cyrillic(c: char) -> bool {
    ('\u{400}'..='\u{4ff}').contains(&c) && c.is_alphabetic()
}

/// Whether `c` is a Latin letter above ASCII. The signs `µ`, `ª` and `º` are none here.
fn is_accented(c: char) -> bool {
    ('\u{c0}'..='\u{24f}').contains(&c) && c.is_alphabetic()
}

/// Whether the Cyrillic letters `run` can be a word: long enough, in one case behind the first letter, with a vowel and a
/// consonant, and with a letter first that begins words.
fn is_cyrillic_word(run: &str) -> bool {
    let mut behind = run.chars();
    let first = behind.next();
    let is_one_case = behind.clone().all(char::is_lowercase) || run.chars().all(char::is_uppercase);
    let small = run.to_lowercase();
    let is_vowel = |c: char| VOWELS.contains(c);
    run.chars().count() >= WORD_MIN
        && is_one_case
        && small.chars().any(is_vowel)
        && !small.chars().all(is_vowel)
        && first.is_some_and(|c| !"ъьыЪЬЫ".contains(c))
}

/// Whether `run`, of Latin letters, can be a word with accents: long enough, with plain letters, and few accents in a row.
fn is_western_word(run: &str) -> bool {
    let has_plain = run.contains(|c: char| c.is_ascii_alphabetic());
    let mut accents = run.split(|c: char| c.is_ascii_alphabetic()).map(|row| row.chars().count());
    let has_accent = !run.is_ascii();
    has_accent && has_plain && run.chars().count() >= WORD_MIN && accents.all(|row| row <= ACCENTS_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(texts: &[&[u8]]) -> Letters {
        let mut letters = Letters::default();
        texts.iter().for_each(|text| letters.text(text));
        letters
    }

    #[test]
    fn cyrillic_letters_make_words_in_their_page_only() {
        let letters = of(&[b"\xc1\xe5\xe7-\xf2"]);
        assert_eq!(letters.page(), Some(CodePage::Windows1251));
        assert_eq!(letters.words(CodePage::Windows1251).example.as_deref(), Some("Без"));
        assert_eq!(letters.western, Words::default());
        assert_eq!(of(&[b"\xcf\xd0\xce\xc1\xc0 5"]).page(), Some(CodePage::Windows1251), "in capitals");
    }

    #[test]
    fn letters_with_accents_make_words_among_plain_ones_only() {
        for text in [
            &b"Gr\xf6\xdfe"[..],
            b"temp\xe9rature",
            b"Pr\xfcfung 2",
            b"\xe9t\xe9",
            b"cr\xe9\xe9e",
        ] {
            let letters = of(&[text]);
            assert_eq!(letters.page(), Some(CodePage::Windows1252), "{text:?}");
            assert_eq!(letters.cyrillic, Words::default(), "{text:?}");
        }
    }

    #[test]
    fn what_is_too_short_or_no_word_speaks_for_neither() {
        let texts: [&[u8]; 7] = [
            b"20 \xb0C, 5 \xb5m \xb1 1",
            // a unit of two letters
            b"532 \xed\xec",
            b"\xc4 \xd6",
            // no vowel, none but vowels, cases mixed
            b"\xc4\xd6\xdc",
            b"\xe0\xe5\xe8",
            b"\xef\xd0\xee\xc1",
            b"plain",
        ];
        for text in texts {
            assert_eq!(of(&[text]).page(), None, "{text:?}");
        }
    }

    #[test]
    fn words_of_both_pages_leave_it_open_until_one_has_far_more() {
        let (western, cyrillic) = (&b"Gr\xf6\xdfe"[..], &b"\xcf\xf0\xee\xe1\xe0"[..]);
        assert_eq!(of(&[western, cyrillic]).page(), None);
        assert_eq!(of(&[western, cyrillic, cyrillic]).page(), None);
        assert_eq!(of(&[western, cyrillic, cyrillic, cyrillic]).page(), Some(CodePage::Windows1251));
    }

    #[test]
    fn the_name_of_the_file_counts_as_a_text() {
        assert_eq!(Letters::default().with_name("Проба 5.ngs").page(), Some(CodePage::Windows1251));
        assert_eq!(Letters::default().with_name("Prüfung.ngs").page(), Some(CodePage::Windows1252));
        assert_eq!(Letters::default().with_name("sample 5.ngs").page(), None);
        assert_eq!(of(&[b"Gr\xf6\xdfe"]).with_name("Проба.ngs").page(), None, "they disagree");
    }

    #[test]
    fn a_long_example_is_cut() {
        let letters = of(&[&[0xe0, 0xe1].repeat(100)]);
        let example = letters.cyrillic.example.expect("a word");
        assert_eq!(example.chars().count(), EXAMPLE_MAX);
    }
}
