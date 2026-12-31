//! The texts a capture carries: names, descriptions and comments.

/// A text of a capture, kept up to a limit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Text {
    /// What is kept of it.
    pub kept: String,
    /// The file has more of it.
    pub is_cut: bool,
}

impl Text {
    /// The text in `bytes`, of which `MAX` bytes are kept; `None` for an empty one.
    pub(crate) fn read<const MAX: usize>(bytes: &[u8]) -> Option<Self> {
        let mut text = None;
        Self::add::<MAX>(&mut text, bytes);
        text
    }

    /// Adds the text in `bytes` to `texts` on a line of its own, unless it is empty. It ends at its first zero byte, which
    /// ends a string where a writer put one. `MAX` bytes are kept of all of them, cut between two letters.
    pub(crate) fn add<const MAX: usize>(texts: &mut Option<Self>, bytes: &[u8]) {
        let bytes = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
        if bytes.is_empty() {
            return;
        }
        let Self { kept, is_cut } = texts.get_or_insert_default();
        if *is_cut {
            return;
        }
        if !kept.is_empty() {
            kept.push('\n');
        }
        kept.push_str(&String::from_utf8_lossy(bytes));
        let end = kept.floor_char_boundary(MAX);
        *is_cut = end < kept.len();
        kept.truncate(end);
    }
}
