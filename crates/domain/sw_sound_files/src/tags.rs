//! The tags of a file as its head keeps them.

/// Most tags kept of a file; the rest are left out.
pub(crate) const TAGS_MAX: usize = 64;
/// Most bytes kept of a tag's name or value; a longer one is cut at a character's boundary.
const TAG_BYTES_MAX: usize = 1024;

/// The tags read of a file so far.
#[derive(Debug, Default)]
pub(crate) struct Tags(Vec<(String, String)>);

impl Tags {
    /// Keeps the tag `name` of `value` as [Self::keep] does, without the space around the value; an empty one is left out.
    pub(crate) fn put(&mut self, name: &str, value: &str) {
        let value = value.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        if !value.is_empty() {
            self.keep(name, value);
        }
    }

    /// Keeps the tag `name` of `value`, each cut to what a head holds; one kept already and one past the most a head holds
    /// are left out.
    pub(crate) fn keep(&mut self, name: &str, value: &str) {
        if self.0.len() >= TAGS_MAX {
            return;
        }
        let tag = (cut(name).to_owned(), cut(value).to_owned());
        if !self.0.contains(&tag) {
            self.0.push(tag);
        }
    }

    /// The tags kept, in the file's order.
    pub(crate) fn into_list(self) -> Vec<(String, String)> {
        self.0
    }
}

/// `text` cut to at most [TAG_BYTES_MAX] bytes, at a character's boundary.
fn cut(text: &str) -> &str {
    let end = (0..=TAG_BYTES_MAX.min(text.len())).rev().find(|at| text.is_char_boundary(*at));
    text.get(..end.unwrap_or(0)).unwrap_or_default()
}

/// The text `bytes` hold, one byte a character: Latin-1.
pub(crate) fn latin(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(*byte)).collect()
}

/// The text of a chunk that names no character set: UTF-8 where it is, else Latin-1.
pub(crate) fn text(bytes: &[u8]) -> String {
    str::from_utf8(bytes).map_or_else(|_| latin(bytes), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::{TAG_BYTES_MAX, TAGS_MAX, Tags, text};

    #[test]
    fn tags_are_cut_counted_and_kept_once() {
        let mut tags = Tags::default();
        tags.put("title", " tone\0\0");
        tags.put("title", "tone");
        tags.put("comment", "\0");
        tags.put("comment", &"ä".repeat(TAG_BYTES_MAX));
        for n in 0..TAGS_MAX {
            tags.put("more", &n.to_string());
        }
        let list = tags.into_list();
        assert_eq!(list.first(), Some(&("title".to_owned(), "tone".to_owned())));
        assert_eq!(list.get(1).map(|(_, value)| value.len()), Some(TAG_BYTES_MAX));
        assert_eq!(list.len(), TAGS_MAX);
    }

    #[test]
    fn text_is_utf_8_or_latin_1() {
        assert_eq!((text("é".as_bytes()), text(&[0xe9])), ("é".to_owned(), "é".to_owned()));
    }
}
