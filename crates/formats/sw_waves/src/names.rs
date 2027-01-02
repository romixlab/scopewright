//! The names of scopes and signals as they are kept, in files that are not made of words.

use crate::scopes::NAME_MAX;
use eventfull_reader_module::module_api::misleads;

/// `text` as a name: without letters that draw nothing or turn what stands beside them, and cut to [NAME_MAX] bytes.
pub(crate) fn name(text: &str) -> String {
    let shown = |letter: char| if misleads(letter) { '\u{fffd}' } else { letter };
    let mut name: String = text.chars().take(NAME_MAX).map(shown).collect();
    name.truncate(name.floor_char_boundary(NAME_MAX));
    name
}

#[cfg(test)]
mod tests {
    use super::{NAME_MAX, name};

    #[test]
    fn a_name_is_short_and_shows_all_it_has() {
        assert_eq!(name("bus[7:0]"), "bus[7:0]");
        assert_eq!(name("a\u{202e}b\n"), "a\u{fffd}b\u{fffd}");
        let long = name(&"ä".repeat(NAME_MAX));
        assert_eq!(long.len(), NAME_MAX);
    }
}
