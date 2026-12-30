//! The bytes of a packet, 16 a line, in hexadecimal and as text.

use egui::text::LayoutJob;
use egui::{Color32, FontId, TextFormat, TextStyle, Ui};
use std::ops::Range;
use sw_net_api::{PacketDetailOwned, PacketRowOwned};
use ve_theme::Tokens;

/// Bytes of one line.
const LINE: usize = 16;

/// Draws the bytes of `detail`, those of the row `marked` on the ground of a selection.
pub(crate) fn draw(ui: &mut Ui, detail: &PacketDetailOwned, marked: Option<&PacketRowOwned>) {
    let place = |bytes: u32| usize::try_from(bytes).unwrap_or(usize::MAX);
    let marked = marked.map_or(0..0, |row| place(row.at.get())..place(row.at.get().saturating_add(row.length.get())));
    let tokens = Tokens::of_ui(ui);
    let font = TextStyle::Monospace.resolve(ui.style());
    let mut job = LayoutJob::default();
    for (line, bytes) in detail.bytes.chunks(LINE).enumerate() {
        let from = line * LINE;
        push(&mut job, &format!("{from:04x}  "), (&font, tokens.colors.text_muted), Color32::TRANSPARENT);
        for (nth, piece) in pieces(from..from + bytes.len(), &marked).into_iter().enumerate() {
            let ground = if nth == 1 { tokens.colors.selection } else { Color32::TRANSPARENT };
            let hex: String = piece.filter_map(|at| detail.bytes.get(at)).map(|byte| format!("{byte:02x} ")).collect();
            push(&mut job, &hex, (&font, tokens.colors.text), ground);
        }
        let room = "   ".repeat(LINE - bytes.len());
        let text: String = bytes.iter().map(|byte| if byte.is_ascii_graphic() { char::from(*byte) } else { '.' }).collect();
        push(&mut job, &format!("{room} {text}\n"), (&font, tokens.colors.text_muted), Color32::TRANSPARENT);
    }
    ui.label(job);
    let shown = u32::try_from(detail.bytes.len()).unwrap_or(u32::MAX);
    if shown < detail.kept.get() {
        ui.label(format!("The first {shown} of {}.", detail.kept));
    }
}

/// The bytes of the line `line` before those `marked`, those marked, and those after.
fn pieces(line: Range<usize>, marked: &Range<usize>) -> [Range<usize>; 3] {
    let from = marked.start.clamp(line.start, line.end);
    let to = marked.end.clamp(from, line.end);
    [line.start..from, from..to, to..line.end]
}

fn push(job: &mut LayoutJob, text: &str, (font, color): (&FontId, Color32), ground: Color32) {
    job.append(text, 0.0, TextFormat { background: ground, ..TextFormat::simple(font.clone(), color) });
}

#[cfg(test)]
mod tests {
    use super::pieces;

    #[test]
    fn a_line_is_cut_where_the_marked_bytes_begin_and_end() {
        assert_eq!(pieces(16..32, &(20..40)), [16..20, 20..32, 32..32]);
        assert_eq!(pieces(0..16, &(20..40)), [0..16, 16..16, 16..16]);
        assert_eq!(pieces(48..50, &(20..40)), [48..48, 48..48, 48..50]);
    }
}
