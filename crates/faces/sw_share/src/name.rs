//! The names people give themselves and their projects, as they come from another PC.

/// Whether `c` shows nothing or changes how the text around it shows, so that a name could look like another.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
            | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

/// The name a guest gives itself, without the space around it; `None` where it is empty, has more than `chars_max`
/// characters, or holds one that does not show.
pub(crate) fn guest(name: &str, chars_max: usize) -> Option<&str> {
    let name = name.trim();
    let fits = !name.is_empty() && name.chars().take(chars_max.saturating_add(1)).count() <= chars_max;
    (fits && !name.chars().any(is_hidden)).then_some(name)
}

/// The title of a project as it is shown: what does not show is left out, and what is past `len_max` bytes cut off.
pub(crate) fn title(title: &str, len_max: usize) -> String {
    let mut shown = String::new();
    for c in title.trim().chars().filter(|c| !is_hidden(*c)) {
        if shown.len() + c.len_utf8() > len_max {
            break;
        }
        shown.push(c);
    }
    if shown.is_empty() { "Unnamed project".to_owned() } else { shown }
}

#[cfg(test)]
mod tests {
    use super::{guest, title};

    #[test]
    fn a_name_is_taken_up_to_the_limit_and_without_hidden_characters() {
        assert_eq!(guest("  Ada  ", 32), Some("Ada"));
        assert_eq!(guest(&"é".repeat(32), 32).map(|name| name.chars().count()), Some(32));
        assert_eq!(guest(&"é".repeat(33), 32), None, "one character over the limit");
        for name in ["", "   ", "a\nb", "a\u{202e}b", "a\u{200b}b", "\u{0}"] {
            assert_eq!(guest(name, 32), None, "{name:?}");
        }
    }

    #[test]
    fn a_title_loses_what_does_not_show_and_what_is_too_long() {
        assert_eq!(title("a\u{202e}b\n", 128), "ab");
        assert_eq!(title("ééé", 5), "éé");
        assert_eq!(title("\u{200b}", 5), "Unnamed project");
    }
}
