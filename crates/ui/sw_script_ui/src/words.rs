//! The words of a script's text, and its places as characters and bytes.
//!
//! The text may be anything a person or an agent wrote, so nothing here needs it to be right Rhai.

use egui::text::CharIndex;
use std::ops::Range;
use sw_script_api::TextPlace;

/// The words of Rhai that are no names.
const KEYWORDS: [&str; 31] = [
    "as", "break", "catch", "const", "continue", "do", "else", "export", "false", "fn", "for", "global", "if", "import", "in", "is", "let",
    "loop", "private", "return", "static", "switch", "this", "throw", "true", "try", "until", "while", "Fn", "call", "curry",
];

/// What a piece of the text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Word {
    Plain,
    Keyword,
    Call,
    Text,
    Number,
    Comment,
}

/// The place of the character `at` of `text`.
pub(crate) fn place_of(text: &str, at: CharIndex) -> TextPlace {
    let (mut line, mut column) = (1, 1);
    for c in text.chars().take(at.0) {
        (line, column) = if c == '\n' { (line + 1, 1) } else { (line, column + 1) };
    }
    TextPlace { line, column }
}

/// The character of `text` at `place`; `None` when the text has no such line.
pub(crate) fn index_of(text: &str, place: TextPlace) -> Option<CharIndex> {
    let above = usize::try_from(place.line).ok()?.checked_sub(1)?;
    let lines: Vec<&str> = text.split('\n').take(above + 1).collect();
    let line = lines.get(above)?;
    let before: usize = lines[..above].iter().map(|line| line.chars().count() + 1).sum();
    let within = usize::try_from(place.column).ok()?.saturating_sub(1).min(line.chars().count());
    Some(CharIndex(before + within))
}

/// The byte the character `at` of `text` starts at; the end of `text` after its last.
pub(crate) fn byte_of(text: &str, at: CharIndex) -> usize {
    text.char_indices().nth(at.0).map_or(text.len(), |(at, _)| at)
}

/// The path of names, dots and indices that ends before the character `at` of `text`; empty when none does.
pub(crate) fn path_before(text: &str, at: CharIndex) -> &str {
    let before = &text[..byte_of(text, at)];
    let is_path = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '[' | ']');
    &before[before.trim_end_matches(is_path).len()..]
}

/// `text` in pieces, each with what it is; together they are the whole text.
pub(crate) fn words(text: &str) -> Vec<(Range<usize>, Word)> {
    let mut words: Vec<(Range<usize>, Word)> = Vec::new();
    let mut at = 0;
    while let Some(first) = text[at..].chars().next() {
        let (long, word) = first_word(&text[at..], first);
        let end = at + long;
        match words.last_mut() {
            Some((range, Word::Plain)) if word == Word::Plain => range.end = end,
            _ => words.push((at..end, word)),
        }
        at = end;
    }
    words
}

/// The length in bytes and the kind of the word `text` starts with, whose first character is `first`.
fn first_word(text: &str, first: char) -> (usize, Word) {
    let while_so = |is_so: fn(char) -> bool| text.find(|c: char| !is_so(c)).unwrap_or(text.len());
    match first {
        '/' if text.starts_with("//") => (while_so(|c| c != '\n'), Word::Comment),
        '/' if text.starts_with("/*") => (comment(text), Word::Comment),
        '"' | '\'' | '`' => (quoted(text, first), Word::Text),
        '0'..='9' => (number(text), Word::Number),
        c if c.is_alphabetic() || c == '_' => {
            let long = while_so(|c| c.is_alphanumeric() || c == '_');
            let (name, rest) = text.split_at(long);
            let word = if KEYWORDS.contains(&name) {
                Word::Keyword
            } else if rest.starts_with('(') {
                Word::Call
            } else {
                Word::Plain
            };
            (long, word)
        }
        c => (c.len_utf8(), Word::Plain),
    }
}

/// The length of the comment `text` starts with; one inside it is part of it, as in Rhai.
fn comment(text: &str) -> usize {
    let (mut at, mut depth) = (0, 0_u32);
    while let Some(next) = text[at..].chars().next() {
        let rest = &text[at..];
        if rest.starts_with("/*") {
            (at, depth) = (at + 2, depth + 1);
        } else if rest.starts_with("*/") {
            (at, depth) = (at + 2, depth - 1);
            if depth == 0 {
                return at;
            }
        } else {
            at += next.len_utf8();
        }
    }
    text.len()
}

/// The length of the text in `quote` that `text` starts with. One in `"` or `'` ends with its line.
fn quoted(text: &str, quote: char) -> usize {
    let mut is_escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' if quote != '`' => is_escaped = true,
            '\n' if quote != '`' => return at,
            _ if c == quote => return at + c.len_utf8(),
            _ => {}
        }
    }
    text.len()
}

/// The length of the number `text` starts with. A point is part of it only before a digit: `0..5` is a range.
fn number(text: &str) -> usize {
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let is_point = c == '.' && chars.peek().is_some_and(|(_, next)| next.is_ascii_digit());
        if !(c.is_ascii_alphanumeric() || c == '_' || is_point) {
            return at;
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(&str, Word)> {
        words(text).into_iter().map(|(range, word)| (&text[range], word)).collect()
    }

    #[test]
    fn the_pieces_are_the_whole_text() {
        for text in [
            "",
            "let a = \"ü\\\"",
            "/* a /* b */",
            "`a\nb` 'x",
            "0..5 1.5e3 é(1)",
            "// höhe\n\n#{ a: 1 }",
        ] {
            let joined: String = kinds(text).into_iter().map(|(piece, _)| piece).collect();
            assert_eq!(joined, text);
        }
    }

    #[test]
    fn each_word_has_its_colour() {
        let found = kinds("let a = f(\"s\", 1.5); // c");
        let of = |word| found.iter().filter(|(_, is)| *is == word).map(|(piece, _)| *piece).collect::<Vec<_>>();
        assert_eq!(of(Word::Keyword), ["let"]);
        assert_eq!(of(Word::Call), ["f"]);
        assert_eq!(of(Word::Text), ["\"s\""]);
        assert_eq!(of(Word::Number), ["1.5"]);
        assert_eq!(of(Word::Comment), ["// c"]);
    }

    #[test]
    fn a_range_is_two_numbers() {
        assert_eq!(kinds("0..5"), [("0", Word::Number), ("..", Word::Plain), ("5", Word::Number)]);
    }

    #[test]
    fn the_path_before_a_place_starts_behind_what_is_no_path() {
        let text = "é(pw0.uart[1].wri";
        assert_eq!(path_before(text, CharIndex(text.chars().count())), "pw0.uart[1].wri");
        assert_eq!(path_before(text, CharIndex(2)), "");
    }

    #[test]
    fn a_place_and_its_character_are_the_same() {
        let text = "é\nab\n";
        for at in (0..=text.chars().count()).map(CharIndex) {
            assert_eq!(index_of(text, place_of(text, at)), Some(at));
        }
        assert_eq!(index_of(text, TextPlace { line: 9, column: 1 }), None);
    }
}
