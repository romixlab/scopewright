//! Where a place of a script is: what is begun there, and the brackets around it.
//!
//! The text is unfinished while it is typed, so no parser reads it. One pass to the place skips the comments and the
//! texts and keeps the open brackets.

use sw_api_types::PATH_MAX;
use sw_script_api::TextPlace;

/// Most brackets open at a place; deeper nothing is offered.
const OPEN_MAX: usize = 64;
/// The signs of two letters with a `=` or a `:` that gives no value and ends no key.
const PAIRS: [&str; 16] = [
    "==", "=>", "::", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "||", "&&",
];

/// An open bracket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Open<'t> {
    /// `{`, or the whole text.
    Block,
    /// `(` after a path, which is empty for one that only groups.
    Call(&'t str),
    /// `[` after a path.
    Index,
    /// `[` of a list.
    List,
    /// `#{`.
    Map,
}

/// An open bracket and what stands in it so far.
#[derive(Debug, Clone)]
pub struct Frame<'t> {
    /// The bracket.
    pub open: Open<'t>,
    /// How many values a comma ended.
    pub place: usize,
    /// The keys whose values a comma ended.
    pub keys: Vec<&'t str>,
    /// The key of a map whose value is being written.
    pub key: Option<&'t str>,
    /// The path a value is being given to: `pw0.led` after `pw0.led =`.
    pub assigned: Option<&'t str>,
    /// Where the value being written starts, in bytes.
    since: usize,
}

/// A place in a text.
#[derive(Debug, Clone)]
pub struct Cursor<'t> {
    /// The path, name or text begun there; a text with its opening quote.
    pub begun: &'t str,
    /// Whether [Self::begun] is a text.
    pub is_text: bool,
    /// Whether nothing but [Self::begun] stands where a value or a key starts.
    pub is_start: bool,
    /// The open brackets, the outermost first; the first is the whole text.
    pub frames: Vec<Frame<'t>>,
}

impl<'t> Frame<'t> {
    fn new(open: Open<'t>, since: usize) -> Self {
        Self {
            open,
            place: 0,
            keys: Vec::new(),
            key: None,
            assigned: None,
            since,
        }
    }

    /// A value ended before `since`.
    fn next(&mut self, since: usize) {
        self.place = self.place.saturating_add(1);
        self.keys.extend(self.key.take());
        self.assigned = None;
        self.since = since;
    }

    /// A statement ended before `since`.
    fn restart(&mut self, since: usize) {
        self.key = None;
        self.assigned = None;
        self.since = since;
    }
}

/// The text before `at`; all of it when `at` lies behind its end.
fn before(text: &str, at: TextPlace) -> &str {
    let zero_based = |from_one: u32| usize::try_from(from_one).unwrap_or(usize::MAX).saturating_sub(1);
    let mut start = 0;
    for (number, line) in text.split_inclusive('\n').enumerate() {
        if number == zero_based(at.line) {
            let line = line.trim_end_matches(['\n', '\r']);
            let column = line.char_indices().nth(zero_based(at.column)).map_or(line.len(), |(at, _)| at);
            return &text[..start + column];
        }
        start += line.len();
    }
    text
}

/// The path that ends `text`: names, dots and whole indices. Empty when none does.
fn path_ending(text: &str) -> &str {
    let mut start = text.len();
    let mut depth = 0_usize;
    for (at, c) in text.char_indices().rev() {
        if text.len() - at > PATH_MAX {
            break;
        }
        match c {
            ']' => depth += 1,
            '[' if depth > 0 => depth -= 1,
            '\n' => break,
            _ if depth > 0 || c.is_alphanumeric() || matches!(c, '_' | '.') => {}
            _ => break,
        }
        if depth == 0 {
            start = at;
        }
    }
    &text[start..]
}

/// What stands at some place between the brackets.
enum Piece {
    /// Something of so many bytes that says nothing here.
    Skip(usize),
    /// A text that ends after so many bytes.
    Text(usize),
    /// A text without its end.
    OpenText,
    /// A comment or a text of another form without its end.
    Closed,
}

/// The place `at` in `text`. `None` in a comment, in a text of another form than `"…"`, and in too many brackets.
#[must_use]
pub fn cursor(text: &str, at: TextPlace) -> Option<Cursor<'_>> {
    let before = before(text, at);
    let mut frames = vec![Frame::new(Open::Block, 0)];
    let mut at = 0;
    while let Some(c) = before[at..].chars().next() {
        match piece(&before[at..], c) {
            Piece::Closed => return None,
            Piece::OpenText => return Some(ended(before, at, frames, true)),
            Piece::Text(len) => at += len,
            Piece::Skip(len) => {
                bracket(before, at, c, &mut frames);
                at += len;
            }
        }
        if frames.len() > OPEN_MAX {
            return None;
        }
    }
    let begun = path_ending(before);
    Some(ended(before, before.len() - begun.len(), frames, false))
}

fn ended<'t>(before: &'t str, from: usize, frames: Vec<Frame<'t>>, is_text: bool) -> Cursor<'t> {
    let since = frames.last().map_or(0, |frame| frame.since);
    Cursor {
        begun: &before[from..],
        is_text,
        is_start: before.get(since..from).is_some_and(|gap| gap.trim().is_empty()),
        frames,
    }
}

/// What `rest` starts with, whose first character is `c`.
fn piece(rest: &str, c: char) -> Piece {
    let is_double = |second: char| rest[c.len_utf8()..].starts_with(second);
    match c {
        '/' if is_double('/') => until(rest, "\n", 2),
        '/' if is_double('*') => comment(rest),
        '"' => quoted(rest),
        '`' => until(rest, "`", 1),
        '\'' => letter(rest),
        '#' => hashes(rest),
        _ if PAIRS.iter().any(|pair| rest.starts_with(pair)) => Piece::Text(2),
        _ => Piece::Skip(c.len_utf8()),
    }
}

/// The text of `rest` that ends with the first `end` behind its first `from` bytes.
fn until(rest: &str, end: &str, from: usize) -> Piece {
    rest[from..].find(end).map_or(Piece::Closed, |at| Piece::Text(from + at + end.len()))
}

/// The letter in quotes `rest` starts with, or a quote that ends nothing.
fn letter(rest: &str) -> Piece {
    let to_end = if rest.starts_with("'\\") { 3 } else { 2 };
    match rest.char_indices().nth(to_end) {
        None => Piece::Closed,
        Some((at, '\'')) => Piece::Text(at + 1),
        Some(_) => Piece::Skip(1),
    }
}

/// What starts with `#`: a map, or a text between hashes in which nothing is escaped.
fn hashes(rest: &str) -> Piece {
    if rest.starts_with("#{") {
        return Piece::Skip(2);
    }
    let count = rest.len() - rest.trim_start_matches('#').len();
    if rest[count..].starts_with('"') {
        until(rest, &format!("\"{}", "#".repeat(count)), count + 1)
    } else {
        Piece::Skip(count)
    }
}

/// The comment `rest` starts with, which may hold others.
fn comment(rest: &str) -> Piece {
    let mut depth = 0_usize;
    let mut at = 0;
    while at < rest.len() {
        let here = &rest.as_bytes()[at..];
        if here.starts_with(b"/*") {
            depth += 1;
            at += 2;
        } else if here.starts_with(b"*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return Piece::Text(at);
            }
        } else {
            at += 1;
        }
    }
    Piece::Closed
}

/// The text in double quotes `rest` starts with. A line's end ends it too, as it is not closed yet while it is typed.
fn quoted(rest: &str) -> Piece {
    let mut is_escaped = false;
    for (at, c) in rest.char_indices().skip(1) {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '"' | '\n' => return Piece::Text(at + 1),
            _ => {}
        }
    }
    Piece::OpenText
}

/// The frame that `c` at `at` of `text` opens.
fn opened(text: &str, at: usize, c: char) -> Option<Frame<'_>> {
    let after = at + c.len_utf8();
    let is_after_path = text[..at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | ']' | ')'));
    let (open, since) = match c {
        '(' => (Open::Call(path_ending(&text[..at])), after),
        '[' if is_after_path => (Open::Index, after),
        '[' => (Open::List, after),
        '{' => (Open::Block, after),
        '#' if text[at..].starts_with("#{") => (Open::Map, after + 1),
        _ => return None,
    };
    Some(Frame::new(open, since))
}

/// Notes what `c` at `at` of `text` opens, closes or separates.
fn bracket<'t>(text: &'t str, at: usize, c: char, frames: &mut Vec<Frame<'t>>) {
    let after = at + c.len_utf8();
    if let Some(frame) = opened(text, at, c) {
        frames.push(frame);
        return;
    }
    if matches!(c, ')' | ']' | '}') && frames.len() > 1 {
        let closed = frames.pop();
        if let (Some(Open::Block), Some(frame)) = (closed.map(|frame| frame.open), frames.last_mut()) {
            frame.restart(after);
        }
        return;
    }
    let Some(frame) = frames.last_mut() else { return };
    match c {
        ',' => frame.next(after),
        ';' => frame.restart(after),
        ':' if frame.open == Open::Map && frame.key.is_none() => {
            frame.key = Some(text[frame.since..at].trim().trim_matches('"'));
            frame.since = after;
        }
        '=' => {
            frame.assigned = Some(path_ending(text[..at].trim_end()));
            frame.since = after;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The place of the `^` in `text`, which stands for the cursor.
    fn at_mark(text: &str) -> Option<Cursor<'_>> {
        let before = &text[..text.find('^').expect("a mark")];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().unwrap_or_default().chars().count() + 1;
        let count = |count: usize| u32::try_from(count).expect("a short text");
        cursor(text, TextPlace { line: count(line), column: count(column) })
    }

    fn innermost(text: &str) -> Frame<'_> {
        at_mark(text).expect(text).frames.pop().expect("the whole text is one")
    }

    #[test]
    fn a_path_is_begun_with_its_indices() {
        for (text, begun) in [
            ("let a = pw0.uart[i + 1].co^", "pw0.uart[i + 1].co"),
            ("a;\nses^sion", "ses"),
            ("uart[ses^", "ses"),
            ("f(x) ^", ""),
            ("\u{e4}\u{f6}.^", "\u{e4}\u{f6}."),
        ] {
            assert_eq!(at_mark(text).expect(text).begun, begun, "{text}");
        }
    }

    #[test]
    fn a_call_knows_its_path_and_argument() {
        let frame = innermost("on_end(|| {\n  pw0.dac.set(1, \"a,(b\", [2, 3], ^");
        assert_eq!((frame.open, frame.place), (Open::Call("pw0.dac.set"), 3));
        assert_eq!(innermost("(^").open, Open::Call(""), "it only groups");
    }

    #[test]
    fn a_map_knows_its_keys() {
        let text = "session.new(#{ name: \"a\", \"other\": 1, third: ^";
        let frame = innermost(text);
        assert_eq!(frame.open, Open::Map);
        assert_eq!((frame.keys, frame.key), (vec!["name", "other"], Some("third")));
        assert!(at_mark(text).expect("a place").is_start, "nothing of the value yet");
        assert_eq!(innermost("f(#{ a: 1, ^").key, None, "a key starts");
    }

    #[test]
    fn a_property_is_given_a_value() {
        assert_eq!(innermost("pw0.led = ^").assigned, Some("pw0.led"));
        for text in [
            "pw0.led == ^",
            "pw0.led = 1; ^",
            "pw0.led += ^",
            "if pw0.led <= ^",
            "x = 1; if a { } ^",
        ] {
            assert_eq!(innermost(text).assigned, None, "{text}");
        }
        assert!(!at_mark("pw0.led = 1 + ^").expect("a place").is_start, "the value has begun");
    }

    #[test]
    fn a_text_is_begun_with_its_quote() {
        let found = at_mark("pw0.mode = \"For^").expect("a place");
        assert!(found.is_text && found.is_start, "{found:?}");
        assert_eq!(found.begun, "\"For");
    }

    #[test]
    fn a_comment_and_other_texts_have_no_place() {
        for text in ["// ses^", "/* a /* b */ ses^", "`ses^", "#\"ses^", "'^"] {
            assert!(at_mark(text).is_none(), "{text}");
        }
        let deep = format!("{}^", "(".repeat(OPEN_MAX + 1));
        assert!(at_mark(&deep).is_none(), "too many brackets");
        let closed = [
            "// a\nses^",
            "/* a /* b */ */ ses^",
            "`a` + ses^",
            "#\"a\\\"# + ses^",
            "'(' + ses^",
            "'\\'' + ses^",
            "\"open\nses^",
        ];
        for text in closed {
            let found = at_mark(text).expect(text);
            assert_eq!((found.begun, found.frames.len()), ("ses", 1), "{text}");
        }
    }

    #[test]
    fn no_text_makes_it_fail() {
        let hard = "a.b[c](#{ \"\u{fc}\\\"\": '\u{fc}', `x` /* y */ // z\n}] ) = == :: #\"q\"# ;";
        let count = |count: usize| u32::try_from(count).expect("a short text");
        for line in 0..4 {
            for column in 0..=hard.chars().count() + 2 {
                let found = cursor(hard, TextPlace { line, column: count(column) });
                assert!(found.is_none_or(|found| !found.frames.is_empty()), "{line}:{column}");
            }
        }
    }
}
