//! What a file says, made safe to show, and what the viewers say themselves.

use crate::open::FileSource;
use core::fmt::Write as _;
use egui::text::TextFormat;
use egui::{Color32, Ui};
use sw_panels::shown;
use ve_basics::trim::bytes_text;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tokens, Tone};
use ww_si::units::Char;
use ww_si::{Bytes, Count};

/// Longest piece of a stranger's text inside a sentence of a viewer: a media type, a path, the reason of an error.
const WORDS_MAX: Count<Char, u32> = Count::new(300);
/// What a tab is shown as: written out as its number it would make most source code unreadable.
const TAB: &str = "    ";

/// `text` for the inside of a sentence: odd characters written out, and cut with `…` where it is too long.
pub(super) fn words(text: &str) -> String {
    let mut chars = text.chars();
    let mut kept = shown(&chars.by_ref().take(WORDS_MAX.get() as usize).collect::<String>());
    if chars.next().is_some() {
        kept.push('…');
    }
    kept
}

/// A piece of the text of a file: tabs as spaces, every other character that does not show written out.
pub(super) fn visible(text: &str) -> String {
    shown(&text.replace('\t', TAB))
}

/// Writes `bytes` to the end of `text`; one that is no UTF-8 stands as its number, such as `\x{e9}`. Whether there
/// was one.
pub(super) fn push_utf8(text: &mut String, bytes: &[u8]) -> bool {
    let mut has_other = false;
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        for byte in chunk.invalid() {
            has_other = true;
            // Writing to a String never fails.
            write!(text, "\\x{{{byte:02x}}}").ok();
        }
    }
    has_other
}

/// `length` as a person reads it: `1.4 MiB`.
// spirit-level: allow(exact-units-bounds) a file may be empty; the bound found is that of a part of a JPEG
pub(super) fn sized(length: Bytes<u64>) -> String {
    bytes_text(length.get())
}

/// How a line of a file is written, in `ink`.
pub(super) fn mono(t: &Tokens, ink: Color32) -> TextFormat {
    t.type_scale.monospace.format(ink)
}

/// At most `most` bytes of `source` from `from` on, also when `source` gives more than it was asked for. It may wait
/// for a disk.
pub(super) fn read_part(source: &dyn FileSource, from: Bytes<u64>, most: Bytes<u32>) -> Result<Vec<u8>, String> {
    let mut part = source.read(from, most)?;
    part.truncate(most.get() as usize);
    Ok(part)
}

/// Says that something could not be read or shown and why, with the button to try again: whether it was clicked.
pub(super) fn failed(ui: &mut Ui, why: &str) -> bool {
    notice(ui, Tone::Crit, words(why));
    ui.add(ActionButton::new("Read again", "Reads the same part of the file once more.")).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_of_a_stranger_is_cut_and_marked() {
        assert_eq!(words("a\u{202e}b"), r"a\u{202e}b");
        let long = words(&"x".repeat(1_000));
        assert_eq!(long.chars().count(), WORDS_MAX.get() as usize + 1);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn a_tab_is_room_and_no_number() {
        assert_eq!(visible("a\tb\u{200b}"), r"a    b\u{200b}");
    }
}
