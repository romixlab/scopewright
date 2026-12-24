//! Characters of a script that do not show, or change how what stands around them reads. A text from somebody else's
//! project may use them to look like another one.

use crate::view::Fault;
use sw_api_types::is_hidden;
use sw_script_api::TextPlace;

/// Most lines that get a warning of their own; one more warning counts the rest.
const LINES_MAX: usize = 20;

/// Most characters one warning names.
const NAMED_MAX: usize = 8;

/// A warning for each line of `text` that holds such characters.
pub(super) fn faults(text: &str) -> Vec<Fault> {
    let mut found = (1..).zip(text.lines()).filter_map(|(line, text)| fault(line, text));
    let mut faults: Vec<Fault> = found.by_ref().take(LINES_MAX).collect();
    let rest = found.count();
    if rest > 0 {
        let message = format!("{rest} more lines hold characters that do not show");
        faults.push(Fault { at: None, message, is_error: false });
    }
    faults
}

// spirit-level: allow(exact-units-plain-number) the line as a TextPlace holds it
fn fault(line: u32, text: &str) -> Option<Fault> {
    let unseen = |c: char| c != '\t' && (c.is_control() || is_hidden(c));
    let first = text.chars().position(unseen)?;
    let mut found = text.chars().filter(|c| unseen(*c));
    let mut names: Vec<String> = found.by_ref().take(NAMED_MAX).map(|c| format!("U+{:04X}", u32::from(c))).collect();
    if found.next().is_some() {
        names.push("more".to_owned());
    }
    let column = u32::try_from(first).unwrap_or(u32::MAX).saturating_add(1);
    Some(Fault {
        at: Some(TextPlace { line, column }),
        message: format!("this line holds characters that do not show: {}", names.join(", ")),
        is_error: false,
    })
}

/// `text` with such characters written out, for a text the person only reads.
pub(crate) fn written_out(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for c in text.chars() {
        let is_plain = matches!(c, '\n' | '\t') || !(c.is_control() || is_hidden(c));
        if is_plain {
            shown.push(c);
        } else {
            shown.extend(c.escape_unicode());
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_reads_as_another_is_named() {
        let found = faults("let a = 1;\n\tprint(\"\u{202e}\u{200b}\");\r\n");
        let [only] = found.as_slice() else { panic!("{found:?}") };
        assert_eq!(only.at, Some(TextPlace { line: 2, column: 9 }));
        assert_eq!(only.message, "this line holds characters that do not show: U+202E, U+200B");
        assert!(!only.is_error);
    }

    #[test]
    fn many_such_lines_are_counted() {
        let found = faults(&"\u{200b}\n".repeat(LINES_MAX + 5));
        assert_eq!(found.len(), LINES_MAX + 1);
        assert_eq!(found.last().map(|fault| fault.message.as_str()), Some("5 more lines hold characters that do not show"));
    }

    #[test]
    fn a_text_to_read_shows_them() {
        assert_eq!(written_out("a\u{202e}b\n\tc"), "a\\u{202e}b\n\tc");
    }
}
