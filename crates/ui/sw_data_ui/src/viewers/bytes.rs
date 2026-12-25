//! The bytes of a file, sixteen to a row, read by the page.

use super::strip::{Rows, Strip};
use super::words::{failed, mono, read_part};
use crate::open::OpenFile;
use crate::reading::{Reader, Reading};
use egui::text::LayoutJob;
use egui::{Label, Ui};
use std::fmt::Write as _;
use std::sync::Arc;
use ve_theme::{Tip, Tokens};
use ww_si::units::{Char, Chunk};
use ww_si::{Bytes, Count, Index};

/// How many bytes a row shows.
const ROW: Bytes<u64> = Bytes::new(16);
/// How much is read at once.
const PAGE: Bytes<u32> = Bytes::new(65_536);
/// Most pages kept. A view that straddles two needs both; the others make going back and forth quick.
const PAGES_KEPT_MAX: usize = 4;
/// The least digits of an offset: enough for 4 GiB.
const OFFSET_DIGITS: u32 = 8;

/// A part of the file that was read.
struct Page {
    at: Index<Chunk, u64>,
    bytes: Vec<u8>,
}

/// The pages of a file that are kept.
#[derive(Default)]
struct Pages {
    kept: Vec<Page>,
}

impl Pages {
    /// Keeps `page`, and drops the one furthest from the page `seen` when there are too many.
    fn keep(&mut self, page: Page, seen: Index<Chunk, u64>) {
        self.kept.retain(|kept| kept.at != page.at);
        self.kept.push(page);
        if self.kept.len() <= PAGES_KEPT_MAX {
            return;
        }
        let away = |page: &Page| page.at.get().abs_diff(seen.get());
        let furthest = self.kept.iter().enumerate().max_by_key(|(_, page)| away(page)).map(|(place, _)| place);
        if let Some(place) = furthest {
            self.kept.swap_remove(place);
        }
    }

    /// The bytes of the row that begins at `from`, empty past the end of what the file gave; `None` while its page is
    /// not kept.
    fn row(&self, from: Bytes<u64>) -> Option<&[u8]> {
        let page = self.kept.iter().find(|page| page.at == page_of(from))?;
        let start = (from.get() % u64::from(PAGE.get())) as usize;
        let rest = page.bytes.get(start..).unwrap_or_default();
        Some(rest.get(..ROW.get() as usize).unwrap_or(rest))
    }
}

/// The page the byte `from` is on.
fn page_of(from: Bytes<u64>) -> Index<Chunk, u64> {
    Index::new(from.get() / u64::from(PAGE.get()))
}

/// The bytes of a file in a tile.
pub(super) struct BytesView {
    file: OpenFile,
    name: String,
    reading: Reading<Page>,
    pages: Pages,
    strip: Strip,
    /// The page asked for last, and why it could not be read once that is known.
    asked: Option<Index<Chunk, u64>>,
    failed: Option<String>,
}

impl BytesView {
    /// The bytes of `file`, read through `reader` as they come into view.
    pub(super) fn new(reader: Reader, file: OpenFile) -> Self {
        Self {
            name: format!("Bytes of {}", file.name()),
            file,
            reading: Reading::new(reader),
            pages: Pages::default(),
            strip: Strip::default(),
            asked: None,
            failed: None,
        }
    }

    /// A frame of the bytes in the room `ui` has; never waits.
    pub(super) fn ui(&mut self, ui: &mut Ui) {
        let seen = page_of(Bytes::new(self.strip.top().get().saturating_mul(ROW.get())));
        match self.reading.poll() {
            Some(Ok(page)) => self.pages.keep(page, seen),
            Some(Err(why)) => self.failed = Some(why),
            None => {}
        }
        if self.failed.as_deref().is_some_and(|why| failed(ui, why)) {
            self.failed = None;
            self.asked = None;
        }
        let digits = offset_digits(self.file.size);
        head(ui, digits);
        let mut missing = None;
        let rows = Rows {
            name: &self.name,
            total: Count::new(self.file.size.get().div_ceil(ROW.get())),
        };
        let (pages, size) = (&self.pages, self.file.size);
        self.strip.ui(ui, &rows, |ui, row| {
            let from = Bytes::new(row.get().saturating_mul(ROW.get()));
            let bytes = pages.row(from);
            if bytes.is_none() {
                missing = missing.or(Some(page_of(from)));
            }
            draw_row(ui, (from, digits), Held::of(bytes, from, size));
        });
        if let Some(page) = missing {
            self.want(page);
        }
    }

    /// Reads `page` unless a read runs, or this page could not be read.
    // spirit-level: allow(exact-units-bounds) the first page is 0; the bound found is a count of rows
    fn want(&mut self, page: Index<Chunk, u64>) {
        if self.reading.is_reading() || (self.failed.is_some() && self.asked == Some(page)) {
            return;
        }
        (self.asked, self.failed) = (Some(page), None);
        let source = Arc::clone(&self.file.source);
        self.reading.ask(move || {
            let from = Bytes::new(page.get().saturating_mul(u64::from(PAGE.get())));
            read_part(&*source, from, PAGE).map(|bytes| Page { at: page, bytes })
        });
    }
}

/// What is known of a row.
enum Held<'a> {
    Bytes(&'a [u8]),
    NotRead,
    /// The file gave less than its length says.
    NotThere,
}

impl<'a> Held<'a> {
    fn of(bytes: Option<&'a [u8]>, from: Bytes<u64>, size: Bytes<u64>) -> Self {
        match bytes {
            None => Self::NotRead,
            Some([]) if from < size => Self::NotThere,
            Some(bytes) => Self::Bytes(bytes),
        }
    }
}

/// How many digits an offset in a file of `size` takes, so that the columns stand still.
fn offset_digits(size: Bytes<u64>) -> Count<Char, u32> {
    let digits = (u64::BITS - size.get().leading_zeros()).div_ceil(4);
    Count::new(digits.max(OFFSET_DIGITS))
}

/// The names of the columns.
fn head(ui: &mut Ui, digits: Count<Char, u32>) {
    let t = Tokens::of_ui(ui);
    let mut places = String::new();
    for place in 0..ROW.get() {
        // Writing to a String never fails.
        write!(places, "{place:02x} ").ok();
    }
    let text = format!("{:<width$}  {places}  Text", "Offset", width = digits.get() as usize);
    let label = ui.add(Label::new(LayoutJob::single_section(text, mono(&t, t.colors.text_muted))).extend());
    Tip::new("Offset, bytes and text")
        .text(
            "Where a row begins, counted in bytes from the start of the file, then its bytes, all as hexadecimal numbers, \
             then the bytes as letters. A dot stands for a byte that is no letter.",
        )
        .show(label);
}

fn draw_row(ui: &mut Ui, (from, digits): (Bytes<u64>, Count<Char, u32>), held: Held<'_>) {
    let t = Tokens::of_ui(ui);
    let mut job = LayoutJob::default();
    let (quiet, ink) = (mono(&t, t.colors.text_muted), mono(&t, t.colors.text));
    job.append(&format!("{:0width$x}  ", from.get(), width = digits.get() as usize), 0.0, quiet.clone());
    match held {
        Held::Bytes(bytes) => {
            job.append(&hex(bytes), 0.0, ink);
            job.append(&letters(bytes), 0.0, quiet);
        }
        Held::NotRead => job.append("not read yet", 0.0, quiet),
        Held::NotThere => job.append("not there: the file is shorter than it says", 0.0, quiet),
    }
    ui.add(Label::new(job).extend());
}

/// `bytes` as numbers, as wide as a full row.
fn hex(bytes: &[u8]) -> String {
    let mut text = String::new();
    for byte in bytes {
        // Writing to a String never fails.
        write!(text, "{byte:02x} ").ok();
    }
    format!("{text:<width$}  ", width = 3 * ROW.get() as usize)
}

/// `bytes` as letters, a dot for each that is none.
fn letters(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| {
            if byte.is_ascii_graphic() || *byte == b' ' {
                char::from(*byte)
            } else {
                '.'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn few_pages_are_kept_and_those_in_view_stay() {
        let mut pages = Pages::default();
        for at in 0..20 {
            pages.keep(Page { at: Index::new(at), bytes: vec![0; 32] }, Index::new(19));
        }
        let mut kept: Vec<u64> = pages.kept.iter().map(|page| page.at.get()).collect();
        kept.sort_unstable();
        assert_eq!(kept, [16, 17, 18, 19]);
    }

    #[test]
    fn a_short_row_keeps_the_column_of_its_letters() {
        assert_eq!(hex(b"AB").len(), hex(&[0; 16]).len());
        assert_eq!(letters(b"A \x00\xe9~"), "A ..~");
    }

    #[test]
    fn an_offset_past_4_gib_has_its_room() {
        assert_eq!(offset_digits(Bytes::new(1)), Count::new(8));
        assert_eq!(offset_digits(Bytes::new(1 << 32)), Count::new(9));
    }
}
