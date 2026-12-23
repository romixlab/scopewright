//! The line that hands something of the timeline to an agent.

/// Most bytes of a line handed over.
pub const LINE_MAX: usize = 256;

/// `link` and what it is, as one line for an agent's prompt: `[sw:14 I2C1, 12.4 to 13.1 ms, 38 transfers]`. Text of a
/// device or a file may stand in `what`: characters that control a terminal or turn the direction of the text are left
/// out, and past [LINE_MAX] it is cut at a word, or at a character within one long word. The person presses Enter,
/// never the app.
pub fn line_of(link: &str, what: &str) -> String {
    let link = clean(link);
    let what = clean(what);
    // The brackets, and the space between the two.
    let room = LINE_MAX.saturating_sub(link.len() + 3);
    let what = cut(what.trim(), room);
    let line = if what.is_empty() {
        format!("[{link}")
    } else {
        format!("[{link} {what}")
    };
    format!("{}]", head(&line, LINE_MAX - 1))
}

/// `text` without the characters that do something in place of showing.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() && !is_hidden(*c)).collect()
}

/// Whether `c` is not seen and changes how what stands around it reads: a line separator, a mark or an override of the
/// direction, a character of no width.
fn is_hidden(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// The start of `text`, at most `max` bytes, cut at a character.
fn head(text: &str, max: usize) -> &str {
    text.get(..text.floor_char_boundary(max)).unwrap_or_default()
}

/// The start of `text`, at most `max` bytes, cut after a word where it holds more than one.
fn cut(text: &str, max: usize) -> &str {
    let kept = head(text, max);
    let rest = text.get(kept.len()..).unwrap_or_default();
    if rest.is_empty() {
        return kept;
    }
    let words = if rest.starts_with(' ') {
        Some(kept)
    } else {
        kept.rsplit_once(' ').map(|(words, _)| words)
    };
    words.unwrap_or(kept).trim_end_matches([' ', ','])
}

#[cfg(test)]
mod tests {
    use super::{LINE_MAX, line_of};

    #[test]
    fn a_line_holds_no_control_character_and_is_bounded() {
        assert_eq!(line_of("sw:14", "I2C1,\r\n 12.4 ms\x1b[31m"), "[sw:14 I2C1, 12.4 ms[31m]");
        let long = line_of("sw:1", &"µ".repeat(400));
        assert!(long.len() <= LINE_MAX && long.ends_with("µ]"), "{long}");
    }

    #[test]
    fn a_line_leaves_out_what_turns_the_text_around() {
        assert_eq!(line_of("sw:2", "a\u{202e}b\u{200b}c\u{2028}d\u{feff}"), "[sw:2 abcd]");
    }

    #[test]
    fn a_long_line_ends_at_a_word() {
        let long = line_of("sw:1", &"lane, ".repeat(100));
        assert!(long.len() <= LINE_MAX, "{} bytes", long.len());
        assert!(long.ends_with(" lane]"), "{long}");
        assert!(long.len() > LINE_MAX - "lane, ".len() - 2, "no more is cut than needed: {long}");
    }

    #[test]
    fn a_line_of_exactly_the_most_bytes_is_whole() {
        let what = "x".repeat(LINE_MAX - "[sw:1 ]".len());
        assert_eq!(line_of("sw:1", &what), format!("[sw:1 {what}]"));
        assert_eq!(line_of("sw:1", &what).len(), LINE_MAX);
    }

    #[test]
    fn a_link_alone_is_a_line() {
        assert_eq!(line_of("sw:3", " \n"), "[sw:3]");
    }
}
