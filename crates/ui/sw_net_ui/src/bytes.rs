//! The bytes of a packet, 16 a line, in hexadecimal and as text, each linked with its field.

use crate::selected::{Look, link};
use egui::text::{CCursor, LayoutJob};
use egui::{Color32, FontId, Galley, Pos2, Rect, Response, Role, ScrollArea, Sense, TextFormat, TextStyle, Ui, WidgetInfo, pos2, vec2};
use std::ops::Range;
use std::sync::Arc;
use sw_net_api::{PacketDetailOwned, PacketRowKind, PacketRowOwned};
use ve_basics::hover_link;
use ve_theme::{Tip, Tokens, UiExt as _};

/// Bytes of one line.
const LINE: usize = 16;
/// The letters before the first byte of a line: its place and a gap.
const HEAD: usize = 6;
/// The letters before the text of a line.
const TEXT: usize = HEAD + 3 * LINE + 1;

/// A line as it stands in the window.
struct Line {
    /// The bytes of the packet in it.
    bytes: Range<usize>,
    galley: Arc<Galley>,
    response: Response,
}

/// Draws the bytes of `detail`, those of the row chosen on the ground of a selection. A click on a byte chooses the innermost
/// field it is in.
pub(crate) fn draw(ui: &mut Ui, detail: &PacketDetailOwned, look: &mut Look) {
    let shown = u32::try_from(detail.bytes.len()).unwrap_or(u32::MAX);
    if shown < detail.kept.get() {
        ui.muted_label(format!("The first {shown} of {}.", detail.kept));
    }
    if detail.kept < detail.line.length {
        ui.muted_label(format!("The capture kept {} of {}.", detail.kept, detail.line.length));
    }
    let height = ui.text_style_height(&TextStyle::Monospace);
    let chosen = look.chosen.and_then(|row| detail.rows.get(row)).map_or(0..0, place_of);
    let lines = detail.bytes.len().div_ceil(LINE);
    ScrollArea::both()
        .id_salt("packet bytes")
        .auto_shrink(false)
        .show_rows(ui, height, lines, |ui, seen| {
            if std::mem::take(&mut look.reveals_bytes) && chosen.start < detail.bytes.len() {
                let pitch = height + ui.spacing().item_spacing.y;
                let top = ui.max_rect().top() + ((chosen.start / LINE) as f32 - seen.start as f32) * pitch;
                ui.scroll_to_rect(Rect::from_min_size(pos2(ui.clip_rect().center().x, top), vec2(0.0, height)), None);
            }
            let lines: Vec<Line> = seen.map(|line| ui.push_id(line, |ui| draw_line(ui, detail, line, &chosen)).inner).collect();
            let pointed = lines.iter().find_map(|line| line.byte_at(line.response.hover_pos()?));
            let hovered = pointed.and_then(|byte| innermost(&detail.rows, byte));
            if let Some(row) = hovered.or(look.lit) {
                outline(ui, detail, (row, hovered.is_some()), &lines);
            }
            for line in lines {
                let clicked = line.response.clicked().then(|| line.response.interact_pointer_pos()).flatten();
                if let Some(row) = clicked.and_then(|at| line.byte_at(at)).and_then(|byte| innermost(&detail.rows, byte)) {
                    look.choose_in_tree(detail, row);
                    ui.ctx().request_repaint();
                }
                tip(line.response, detail, pointed);
            }
        });
}

/// How wide a line is.
pub(crate) fn width(ui: &Ui) -> f32 {
    let font = TextStyle::Monospace.resolve(ui.style());
    ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0')) * (TEXT + LINE) as f32
}

/// Says what the byte `pointed` is over the line `response`.
fn tip(response: Response, detail: &PacketDetailOwned, pointed: Option<usize>) {
    let row = pointed.and_then(|byte| innermost(&detail.rows, byte)).and_then(|row| detail.rows.get(row));
    let name = pointed.map_or_else(|| "Bytes".to_owned(), |byte| format!("Byte {byte}"));
    let field = row.map_or_else(String::new, |row| format!("{} {}\n", row.label.as_str(), row.value.as_str()));
    let about = format!("{field}In hexadecimal and as text, a dot for what is no letter. A click on a byte selects its field.");
    Tip::new(name).text(about).show(response);
}

/// Links the bytes of the row `row` in sight with the row: a line around them while either is under the pointer.
fn outline(ui: &Ui, detail: &PacketDetailOwned, (row, is_hovered): (usize, bool), lines: &[Line]) {
    let Some(place) = detail.rows.get(row).map(place_of) else { return };
    let mut is_lit = false;
    for line in lines {
        for (part, area) in line.areas(&place).into_iter().flatten().enumerate() {
            let id = line.response.id.with(("linked", part));
            is_lit |= hover_link(ui, link(detail, row), &ui.interact(area, id, Sense::hover()));
        }
    }
    // an area drawn for the first time is under the pointer from the next frame on
    if is_hovered && !is_lit {
        ui.ctx().request_repaint();
    }
}

impl Line {
    /// Where the bytes `place` of the packet stand in the line, in hexadecimal and as text; `None` where it has none of them.
    fn areas(&self, place: &Range<usize>) -> Option<[Rect; 2]> {
        let [_, within, _] = pieces(self.bytes.clone(), place);
        if within.is_empty() {
            return None;
        }
        let (from, to) = (within.start - self.bytes.start, within.end - self.bytes.start);
        Some([self.letters(HEAD + 3 * from..HEAD + 3 * to), self.letters(TEXT + from..TEXT + to)])
    }

    /// Where `letters` of the line stand in the window.
    fn letters(&self, letters: Range<usize>) -> Rect {
        let area = self.response.rect;
        let x = |letter: usize| area.left() + self.galley.pos_from_cursor(CCursor::new(letter)).left();
        Rect::from_x_y_ranges(x(letters.start)..=x(letters.end), area.y_range())
    }

    /// The byte of the packet at `pointer`.
    fn byte_at(&self, pointer: Pos2) -> Option<usize> {
        let is_there = |byte: &usize| {
            let areas = self.areas(&(*byte..byte.saturating_add(1)));
            areas.is_some_and(|areas| areas.iter().any(|area| area.contains(pointer)))
        };
        self.bytes.clone().find(is_there)
    }
}

/// The line `line` of the bytes of `detail`, those in `chosen` marked.
fn draw_line(ui: &mut Ui, detail: &PacketDetailOwned, line: usize, chosen: &Range<usize>) -> Line {
    let from = line.saturating_mul(LINE);
    let bytes = from..from.saturating_add(LINE).min(detail.bytes.len());
    let job = job(ui, detail, &bytes, chosen);
    let text = job.text.clone();
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let (area, response) = ui.allocate_exact_size(galley.size(), Sense::CLICK);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
    ui.painter().galley(area.min, Arc::clone(&galley), Tokens::of_ui(ui).colors.text);
    Line { bytes, galley, response }
}

/// The text of the line of `bytes`: its place, the bytes in hexadecimal, and as text.
fn job(ui: &Ui, detail: &PacketDetailOwned, bytes: &Range<usize>, chosen: &Range<usize>) -> LayoutJob {
    let tokens = Tokens::of_ui(ui);
    let font = TextStyle::Monospace.resolve(ui.style());
    let (text, muted) = ((&font, tokens.colors.text), (&font, tokens.colors.text_muted));
    let ground = |nth| if nth == 1 { tokens.colors.selection } else { Color32::TRANSPARENT };
    let held = |piece: &Range<usize>| detail.bytes.get(piece.clone()).unwrap_or_default().to_vec();
    let pieces = pieces(bytes.clone(), chosen);
    let mut job = LayoutJob::default();
    push(&mut job, &format!("{:04x}  ", bytes.start), muted, Color32::TRANSPARENT);
    for (nth, piece) in pieces.iter().enumerate() {
        let hex: String = held(piece).iter().map(|byte| format!("{byte:02x} ")).collect();
        push(&mut job, &hex, text, ground(nth));
    }
    let room = "   ".repeat(LINE.saturating_sub(bytes.len()));
    push(&mut job, &format!("{room} "), muted, Color32::TRANSPARENT);
    for (nth, piece) in pieces.iter().enumerate() {
        let letter = |byte: &u8| if byte.is_ascii_graphic() { char::from(*byte) } else { '.' };
        let letters: String = held(piece).iter().map(letter).collect();
        push(&mut job, &letters, muted, ground(nth));
    }
    job
}

/// The bytes that `row` covers.
fn place_of(row: &PacketRowOwned) -> Range<usize> {
    let place = |at: u32| usize::try_from(at).unwrap_or(usize::MAX);
    place(row.at.get())..place(row.at.get().saturating_add(row.length.get()))
}

/// The row of the innermost field that the byte `at` is in: the one of the fewest bytes, and the deepest of those. Fields that
/// share these bytes, as the bits of the flags do, give the group they are in.
fn innermost(rows: &[PacketRowOwned], at: usize) -> Option<usize> {
    // what is told of the whole frame is no field of any byte
    let is_told = |row: &PacketRowOwned| row.kind == PacketRowKind::Field && row.name.starts_with("frame.");
    let holding = rows.iter().enumerate().filter(|(_, row)| place_of(row).contains(&at) && !is_told(row));
    let rank = |row: &PacketRowOwned| (row.length.get(), u8::MAX - row.depth.get());
    let best = holding.clone().map(|(_, row)| rank(row)).min()?;
    let mut alike = holding.filter(|(_, row)| rank(row) == best);
    let (first, row) = alike.next()?;
    if alike.next().is_none() {
        return Some(first);
    }
    let above = rows.iter().enumerate().take(first).rev().find(|(_, above)| above.depth.get() < row.depth.get());
    let group = above.filter(|(_, above)| above.kind == PacketRowKind::Field).map(|(place, _)| place);
    Some(group.unwrap_or(first))
}

/// The bytes of the line `line` before those `marked`, those marked, and those after.
fn pieces(line: Range<usize>, marked: &Range<usize>) -> [Range<usize>; 3] {
    let from = marked.start.clamp(line.start, line.end);
    let to = marked.end.clamp(from, line.end);
    [line.start..from, from..to, to..line.end]
}

fn push(job: &mut LayoutJob, text: &str, (font, color): (&FontId, Color32), ground: Color32) {
    if !text.is_empty() {
        job.append(text, 0.0, TextFormat { background: ground, ..TextFormat::simple(font.clone(), color) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;
    use ww_si::{Bytes, Index};

    #[test]
    fn a_line_is_cut_where_the_marked_bytes_begin_and_end() {
        assert_eq!(pieces(16..32, &(20..40)), [16..20, 20..32, 32..32]);
        assert_eq!(pieces(0..16, &(20..40)), [0..16, 16..16, 16..16]);
        assert_eq!(pieces(48..50, &(20..40)), [48..48, 48..48, 48..50]);
    }

    fn row(kind: PacketRowKind, name: &str, depth: u8, place: Range<u32>) -> PacketRowOwned {
        PacketRowOwned {
            kind,
            depth: Index::new(depth),
            name: MaxLen::new(name.to_owned()).expect("short"),
            label: MaxLen::new(name.to_owned()).expect("short"),
            value: MaxLen::new(String::new()).expect("short"),
            at: Bytes::new(place.start),
            length: Bytes::new(place.end - place.start),
        }
    }

    #[test]
    fn a_byte_is_in_its_innermost_field() {
        use PacketRowKind::{Field, Layer, Trouble};
        let rows = [
            row(Layer, "frame", 0, 0..60),
            row(Field, "frame.len", 1, 0..60),
            row(Layer, "tcp", 0, 34..54),
            row(Field, "tcp.dstport", 1, 36..38),
            row(Field, "tcp.flags", 1, 46..48),
            row(Field, "tcp.flags.syn", 2, 47..48),
            row(Field, "tcp.flags.fin", 2, 47..48),
            row(Trouble, "tcp", 1, 47..47),
        ];
        let name = |at| innermost(&rows, at).and_then(|row| rows.get(row)).map(|row| row.name.as_str().to_owned());
        assert_eq!(name(37).as_deref(), Some("tcp.dstport"));
        assert_eq!(name(40).as_deref(), Some("tcp"), "no field of the layer has it");
        assert_eq!(name(47).as_deref(), Some("tcp.flags"), "two bits of one byte");
        assert_eq!(name(59).as_deref(), Some("frame"), "no layer read it");
        assert_eq!(name(60), None);
    }
}
