//! A note in Markdown, drawn from its blocks (DATA-3).
//!
//! It loads nothing from the web and opens nothing. A picture in it comes from beside the note in the project, and
//! only a PNG or a JPEG is drawn: the name of a note, its own or another, shows as a sentence, so no chain of
//! notes is followed.

use super::lines::other_encoding;
use super::markdown::{Block, Piece, What, blocks_of};
use super::picture::PictureView;
use super::strip::{Step, asked_step, key_area};
use super::words::{failed, mono, push_utf8, read_part, sized, words};
use crate::file::{FileSource, OpenFile};
use crate::reading::{Reader, Reading};
use core::mem;
use egui::text::{LayoutJob, TextFormat};
use egui::{FontId, Frame, Grid, Label, Rect, Response, ScrollArea, Stroke, TextStyle, Ui, UiBuilder, vec2};
use pulldown_cmark::HeadingLevel;
use std::sync::Arc;
use ve_theme::props::{hint, notice};
use ve_theme::{Tip, Tokens, Tone, brand_font};
use ww_si::Bytes;

/// The longest text drawn as a note; a longer one shows as text.
const NOTE_MAX: Bytes<u32> = Bytes::new(256 << 10);
/// Most pictures kept once they are out of view.
const PICTURES_KEPT_MAX: usize = 8;
/// Most pictures at once, in view or not.
const PICTURES_MAX: usize = 32;
/// How high a picture in a note is at most, in points.
const PICTURE_HEIGHT_MAX: f32 = 480.0;
/// The weight of the blocks out of view that a frame measures: a small part of the time a frame has.
const MEASURED_WEIGHT_MAX: usize = 20_000;
/// The least change of a height that another frame is drawn for, in points.
const HEIGHT_CHANGE_MIN: f32 = 0.5;
/// The narrowest a column of a table is made, in points.
const COLUMN_WIDTH_MIN: f32 = 80.0;

/// What a frame of a note says to the viewer around it.
pub(super) enum Said {
    /// A link was clicked: its address, as it stands in the note.
    Link(String),
    /// The file is not drawn as a note, and why; it is to be shown as text.
    NoNote(String),
}

/// What a read of a note gives.
enum Got {
    Note(Note),
    NoNote(String),
}

struct Note {
    blocks: Vec<Block>,
    has_other_bytes: bool,
}

/// A picture of the note, by the address the note gives.
struct Kept {
    address: String,
    view: PictureView,
    in_view: bool,
}

/// The pictures of a note.
struct Pictures {
    reader: Reader,
    source: Arc<dyn FileSource>,
    kept: Vec<Kept>,
}

/// Where the note stands.
#[derive(Default)]
struct Place {
    offset: f32,
    /// How high all of it is.
    content: f32,
    /// How high the part in view is.
    view: f32,
    /// What the blocks were measured with.
    look: Option<Look>,
    /// How high each block is.
    heights: Vec<Height>,
    /// How much higher the blocks above the view turned out since the last frame.
    shift: f32,
    /// The person asked for the end, and it stays in view while blocks near it turn out higher than they were guessed.
    keeps_end: bool,
}

impl Place {
    /// Has each block measured anew where `look` is another than before.
    fn look_with(&mut self, look: Look) {
        if self.look.as_ref() != Some(&look) {
            self.look = Some(look);
            self.heights.iter_mut().for_each(|height| height.is_measured = false);
        }
    }
}

/// How high a block is.
#[derive(Debug, Clone, Copy)]
struct Height {
    points: f32,
    /// It was laid out with the look there is; else this is a guess.
    is_measured: bool,
}

/// What the height of a block depends on: another of these, and each block is measured anew.
#[derive(Debug, Clone, PartialEq)]
struct Look {
    width: f32,
    pixels_per_point: f32,
    /// How high a line of text is, and the least height of a row.
    line: f32,
    row: f32,
    bold: FontId,
}

impl Look {
    fn of(ui: &Ui) -> Self {
        Self {
            width: ui.available_width(),
            pixels_per_point: ui.ctx().pixels_per_point(),
            line: ui.text_style_height(&TextStyle::Body),
            row: ui.spacing().interact_size.y,
            bold: brand_font(ui.ctx(), Tokens::of_ui(ui).type_scale.body.size),
        }
    }
}

/// A note in a tile.
pub(super) struct NoteView {
    name: String,
    file: OpenFile,
    reading: Reading<Got>,
    note: Option<Note>,
    failed: Option<String>,
    place: Place,
    pictures: Pictures,
}

impl NoteView {
    /// The note in `file`, read through `reader`.
    pub(super) fn new(reader: Reader, file: OpenFile) -> Self {
        let mut view = Self {
            name: format!("Note {}", file.name()),
            reading: Reading::new(reader.clone()),
            note: None,
            failed: None,
            place: Place::default(),
            pictures: Pictures { reader, source: Arc::clone(&file.source), kept: Vec::new() },
            file,
        };
        view.read();
        view
    }

    fn read(&mut self) {
        let file = self.file.clone();
        self.reading.ask(move || read(&file));
    }

    /// A frame of the note in the room `ui` has; never waits.
    pub(super) fn ui(&mut self, ui: &mut Ui) -> Option<Said> {
        match self.reading.poll() {
            Some(Ok(Got::Note(note))) => {
                let line = Tokens::of_ui(ui).type_scale.body.line_height;
                let guess = |block: &Block| Height {
                    points: f32::from(block.lines_guessed) * line,
                    is_measured: false,
                };
                self.place = Place {
                    heights: note.blocks.iter().map(guess).collect(),
                    ..Place::default()
                };
                self.note = Some(note);
            }
            Some(Ok(Got::NoNote(why))) => return Some(Said::NoNote(why)),
            Some(Err(why)) => self.failed = Some(why),
            None => {}
        }
        if self.failed.as_deref().is_some_and(|why| failed(ui, why)) {
            self.failed = None;
            self.read();
        }
        let Some(note) = &self.note else {
            if self.failed.is_none() {
                hint(ui, "Reading the note");
            }
            return None;
        };
        if note.has_other_bytes {
            notice(
                ui,
                Tone::Warn,
                r"This note is not all UTF-8. A byte that does not fit stands as its number, such as \x{e9}.",
            );
        }
        let link = scroll(ui, &self.name, note, (&mut self.place, &mut self.pictures));
        self.pictures.let_go();
        link.map(Said::Link)
    }
}

/// Reads and takes apart the note in `file`.
fn read(file: &OpenFile) -> Result<Got, String> {
    if file.size > Bytes::new(u64::from(NOTE_MAX.get())) {
        let (length, most) = (sized(file.size), sized(Bytes::new(u64::from(NOTE_MAX.get()))));
        return Ok(Got::NoNote(format!(
            "This note has {length}, more than the {most} that are drawn as a note. It is shown as text."
        )));
    }
    let bytes = read_part(&*file.source, Bytes::new(0), NOTE_MAX)?;
    if let Some(encoding) = other_encoding(&bytes) {
        return Ok(Got::NoNote(format!("This note is {encoding}, not UTF-8.")));
    }
    let mut text = String::new();
    let has_other_bytes = push_utf8(&mut text, bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes));
    Ok(match blocks_of(&text) {
        Ok(blocks) => Got::Note(Note { blocks, has_other_bytes }),
        Err(why) => Got::NoNote(why),
    })
}

/// Draws the blocks in view, and moves by the keys: the address of the link that was clicked.
fn scroll(ui: &mut Ui, name: &str, note: &Note, (place, pictures): (&mut Place, &mut Pictures)) -> Option<String> {
    let area = key_area(ui, ui.available_rect_before_wrap(), name);
    let mut scroll = ScrollArea::vertical().id_salt("note").auto_shrink(false);
    if let Some(offset) = asked_offset(ui, &area, place) {
        scroll = scroll.vertical_scroll_offset(offset);
    }
    let shown = scroll.show_viewport(ui, |ui, _| draw_blocks(ui, note, (place, pictures)));
    (place.offset, place.content, place.view) = (shown.state.clamped_offset().y, shown.content_size.y, shown.inner_rect.height());
    shown.inner
}

/// Where the note is to stand in this frame; `None` where it stays or the wheel moves it.
fn asked_offset(ui: &Ui, area: &Response, place: &mut Place) -> Option<f32> {
    let shift = mem::take(&mut place.shift);
    let mut asked = None;
    if shift != 0.0 {
        place.offset = (place.offset + shift).max(0.0);
        asked = Some(place.offset);
    }
    if let Some(step) = asked_step(ui, area) {
        let line = Tokens::of_ui(ui).type_scale.body.line_height;
        place.keeps_end = step == Step::Last;
        return Some(offset_after(step, place, line));
    }
    if place.keeps_end {
        let is_moved = ui.input(|input| input.smooth_scroll_delta.y != 0.0 || input.pointer.any_down());
        place.keeps_end = !is_moved;
    }
    if place.keeps_end {
        asked = Some((place.content - place.view).max(0.0));
    }
    asked
}

/// Draws the blocks in view and measures a few of the others: the address of the link that was clicked.
fn draw_blocks(ui: &mut Ui, note: &Note, (place, pictures): (&mut Place, &mut Pictures)) -> Option<String> {
    let width = ui.available_width();
    place.look_with(Look::of(ui));
    let (mut link, mut measured, mut has_moved) = (None, 0, false);
    for (at, (block, height)) in note.blocks.iter().zip(&mut place.heights).enumerate() {
        if is_in_view(ui, height.points) {
            let drawn = ui.push_id(at, |ui| draw_block(ui, block, pictures));
            let points = drawn.response.rect.height();
            has_moved |= (points - height.points).abs() > HEIGHT_CHANGE_MIN;
            *height = Height { points, is_measured: true };
            link = drawn.inner.or(link);
            continue;
        }
        let before = height.points;
        let is_above = ui.cursor().top() < ui.clip_rect().top();
        // A picture is read once it comes into view, so its room stays a guess until then.
        let can_measure = !height.is_measured && !matches!(block.what, What::Picture { .. });
        if can_measure && measured < MEASURED_WEIGHT_MAX {
            measured += block.weight;
            *height = Height { points: measure(ui, (at, block), pictures), is_measured: true };
            place.shift += if is_above { height.points - before } else { 0.0 };
        }
        // The room it had: what is in view moves in the next frame, together with the offset.
        ui.allocate_space(vec2(width, before));
    }
    if measured > 0 || has_moved {
        // More may be left to measure, and what comes after a new height stands right in the next frame only.
        ui.ctx().request_repaint();
    }
    link
}

/// Where the note stands after `step`, with lines of the height `line`.
fn offset_after(step: Step, place: &Place, line: f32) -> f32 {
    let last = (place.content - place.view).max(0.0);
    let page = (place.view - line).max(line);
    let to = match step {
        Step::RowUp => place.offset - line,
        Step::RowDown => place.offset + line,
        Step::PageUp => place.offset - page,
        Step::PageDown => place.offset + page,
        Step::First => 0.0,
        Step::Last => last,
        Step::Left | Step::Right => place.offset,
    };
    to.clamp(0.0, last)
}

/// How high `block`, the one `at` its place, is once it is laid out where it comes next. Nothing of it shows.
fn measure(ui: &mut Ui, (at, block): (usize, &Block), pictures: &mut Pictures) -> f32 {
    let room = ui.available_rect_before_wrap();
    let mut unseen = ui.new_child(UiBuilder::new().id_salt(at).max_rect(room).invisible());
    draw_block(&mut unseen, block, pictures);
    unseen.min_rect().height()
}

/// Whether a block of `height` that comes next shows in the view.
fn is_in_view(ui: &Ui, height: f32) -> bool {
    let top = ui.cursor().top();
    let clip = ui.clip_rect();
    top <= clip.bottom() && top + height >= clip.top()
}

/// Draws `block` behind its marker and its quotes: the address of the link that was clicked.
fn draw_block(ui: &mut Ui, block: &Block, pictures: &mut Pictures) -> Option<String> {
    let t = Tokens::of_ui(ui);
    let quotes = f32::from(block.quotes) * t.space.l;
    let room = ui.available_rect_before_wrap();
    // A deep entry in a narrow tile keeps half of the width.
    let indent = (quotes + f32::from(block.lists) * t.space.xl).min(room.width() / 2.0);
    if let Some(marker) = &block.marker {
        let at = room.min + vec2((indent - t.space.xl).max(0.0), 0.0);
        let beside = Rect::from_min_size(at, vec2(t.space.xl, t.type_scale.body.line_height));
        let job = LayoutJob::single_section(marker.clone(), t.type_scale.body.format(t.colors.text_muted));
        // In a room of its own, so that the block begins at the height of its marker.
        ui.new_child(UiBuilder::new().id_salt("marker").max_rect(beside)).add(Label::new(job).extend());
    }
    let inside = room.with_min_x(room.left() + indent);
    let drawn = ui.scope_builder(UiBuilder::new().max_rect(inside), |ui| draw_what(ui, block, pictures));
    let rect = drawn.response.rect;
    for quote in 0..block.quotes {
        let x = room.left() + f32::from(quote) * t.space.l + t.space.xs;
        ui.painter().vline(x, rect.y_range(), Stroke::new(t.stroke.thick, t.colors.line_strong));
    }
    drawn.inner
}

fn draw_what(ui: &mut Ui, block: &Block, pictures: &mut Pictures) -> Option<String> {
    let t = Tokens::of_ui(ui);
    match &block.what {
        What::Heading(level, pieces) => {
            let size = match level {
                HeadingLevel::H1 => t.type_scale.heading.size,
                HeadingLevel::H2 => t.type_scale.title.size,
                _ => t.type_scale.body.size,
            };
            draw_pieces(ui, pieces, Some(size))
        }
        What::Paragraph(pieces) => draw_pieces(ui, pieces, None),
        What::Code(code) => {
            Frame::new()
                .fill(t.colors.surface_raised)
                .corner_radius(t.radius.s)
                .inner_margin(t.space.s)
                .show(ui, |ui| {
                    ui.add(Label::new(LayoutJob::single_section(code.clone(), mono(&t, t.colors.text))).wrap());
                });
            None
        }
        What::Table(rows) => draw_table(ui, rows),
        What::Picture { address, name } => {
            pictures.draw(ui, address, name);
            None
        }
        What::Rule => {
            ui.separator();
            None
        }
    }
}

fn draw_table(ui: &mut Ui, rows: &[Vec<Vec<Piece>>]) -> Option<String> {
    let columns = rows.iter().map(Vec::len).max().unwrap_or_default().max(1);
    let widest = (ui.available_width() / columns as f32).max(COLUMN_WIDTH_MIN);
    let body = Tokens::of_ui(ui).type_scale.body.size;
    let mut link = None;
    ScrollArea::horizontal().id_salt("table").show(ui, |ui| {
        Grid::new("cells").striped(true).max_col_width(widest).show(ui, |ui| {
            for (at, row) in rows.iter().enumerate() {
                for cell in row {
                    let bold = (at == 0).then_some(body);
                    link = draw_pieces(ui, cell, bold).or(link.take());
                }
                ui.end_row();
            }
        });
    });
    link
}

/// Draws `pieces` as running text, all of them bold and of the size `bold` where that is given: the address of the link
/// that was clicked.
fn draw_pieces(ui: &mut Ui, pieces: &[Piece], bold: Option<f32>) -> Option<String> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for run in pieces.chunk_by(|one, next| one.link == next.link) {
            let mut job = LayoutJob::default();
            for piece in run {
                job.append(&piece.text, 0.0, format_of(ui, piece, bold));
            }
            let Some(address) = run.first().and_then(|piece| piece.link.as_ref()) else {
                ui.add(Label::new(job).wrap());
                continue;
            };
            let link = Tip::new("Link")
                .text(format!("{}\nA click does not open it by itself.", words(address)))
                .show(ui.link(job));
            if link.clicked() {
                clicked = Some(address.to_string());
            }
        }
    });
    clicked
}

fn format_of(ui: &Ui, piece: &Piece, bold: Option<f32>) -> TextFormat {
    let t = Tokens::of_ui(ui);
    let ink = if piece.link.is_some() { t.colors.accent } else { t.colors.text };
    let line = Stroke::new(t.stroke.thin, ink);
    let mut format = if piece.style.is_code {
        mono(&t, ink)
    } else {
        t.type_scale.body.format(ink)
    };
    if piece.style.is_code {
        format.background = t.colors.surface_raised;
    } else if bold.is_some() || piece.style.is_strong {
        format.font_id = brand_font(ui.ctx(), bold.unwrap_or(t.type_scale.body.size));
        format.line_height = None;
    }
    format.italics = piece.style.is_emphasis;
    if piece.style.is_struck {
        format.strikethrough = line;
    }
    if piece.link.is_some() {
        format.underline = line;
    }
    format
}

impl Pictures {
    /// Draws the picture that the note names `address`, which is read once it is in view.
    fn draw(&mut self, ui: &mut Ui, address: &str, name: &str) {
        if is_elsewhere(address) {
            hint(
                ui,
                format!("{name}: a picture outside the project, which is not loaded. Its address is {}", words(address)),
            );
            return;
        }
        let place = self.kept.iter().position(|kept| kept.address == address);
        if place.is_none() && self.kept.len() >= PICTURES_MAX {
            hint(
                ui,
                format!("{name}: not shown, since {PICTURES_MAX} pictures are open. It shows once others are out of view."),
            );
            return;
        }
        let place = place.unwrap_or_else(|| {
            let (source, path) = (Arc::clone(&self.source), address.to_owned());
            let find = Arc::new(move || beside(&*source, &path));
            let view = PictureView::found(self.reader.clone(), name.to_owned(), find);
            self.kept.push(Kept { address: address.to_owned(), view, in_view: true });
            self.kept.len() - 1
        });
        if let Some(kept) = self.kept.get_mut(place) {
            kept.in_view = true;
            let room = vec2(ui.available_width(), PICTURE_HEIGHT_MAX);
            kept.view.ui(ui, room);
        }
    }

    /// Lets go of the oldest pictures out of view past those that are kept.
    fn let_go(&mut self) {
        let mut spare = self.kept.len().saturating_sub(PICTURES_KEPT_MAX);
        self.kept.retain(|kept| {
            let goes = spare > 0 && !kept.in_view;
            spare -= usize::from(goes);
            !goes
        });
        for kept in &mut self.kept {
            kept.in_view = false;
        }
    }
}

/// Whether `address` leads out of the project, as it stands or with its `%2F` and the like decoded.
fn is_elsewhere(address: &str) -> bool {
    names_elsewhere(address) || decoded(address).is_some_and(|address| names_elsewhere(&address))
}

/// Whether `address` names a scheme such as `https:` or `file:`, or another computer.
fn names_elsewhere(address: &str) -> bool {
    let address = address.trim_start();
    if address.starts_with("//") || address.starts_with('\\') || address.starts_with("/\\") {
        return true;
    }
    address.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// The file `address` beside the note. It may wait for a disk; the error is a sentence.
fn beside(source: &dyn FileSource, address: &str) -> Result<OpenFile, String> {
    let found = source.beside(address).or_else(|| source.beside(&decoded(address)?));
    found.ok_or_else(|| format!("The picture {} is not beside this note in the project.", words(address)))
}

/// `address` with each `%20` and the like as the character it stands for; `None` where there is none, or it is no text.
fn decoded(address: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = address.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let number = after.get(..2).filter(|_| *first == b'%').and_then(|two| {
            let high = char::from(*two.first()?).to_digit(16)?;
            let low = char::from(*two.last()?).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()
        });
        bytes.push(number.unwrap_or(*first));
        rest = if number.is_some() { after.get(2..)? } else { after };
    }
    String::from_utf8(bytes).ok().filter(|decoded| decoded != address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_with_a_scheme_or_a_computer_leads_elsewhere() {
        let elsewhere = [
            "https://a.example/b.png",
            "HTTP:x",
            "file:///a/b",
            "data:image/png,A",
            "//a/b.png",
            r"\\a\b",
            " ftp:a",
            "%5C%5Chost%5Cshare%5Ca.png",
            "%2F%2Fhost/a.png",
            "https%3A//host/a.png",
        ];
        for address in elsewhere {
            assert!(is_elsewhere(address), "{address}");
        }
        for address in ["b.png", "a/b.png", "../a.png", "2026/12:30.png", ""] {
            assert!(!is_elsewhere(address), "{address}");
        }
    }

    #[test]
    fn an_address_is_decoded_once_and_only_to_text() {
        assert_eq!(decoded("my%20plot.png").as_deref(), Some("my plot.png"));
        assert_eq!(decoded("a%2520.png").as_deref(), Some("a%20.png"));
        assert_eq!(decoded("plot.png"), None);
        assert_eq!(decoded("%ff"), None);
        assert_eq!(decoded("100%"), None);
    }

    #[test]
    fn keys_stay_inside_the_note() {
        let place = Place { offset: 50.0, content: 1_000.0, view: 100.0, ..Place::default() };
        assert_eq!(offset_after(Step::PageDown, &place, 20.0), 130.0);
        assert_eq!(offset_after(Step::PageUp, &place, 20.0), 0.0);
        assert_eq!(offset_after(Step::Last, &place, 20.0), 900.0);
        assert_eq!(offset_after(Step::First, &place, 20.0), 0.0);
    }
}
