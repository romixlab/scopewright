//! The middle of the page while no entry is there: a table's tile in outline, and the starts over it.

use crate::acts::Act;
use egui::{Align, Align2, Frame, Layout, Margin, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use ve_theme::{Tokens, UiExt as _};

/// What the page of a project without entries says first.
pub const EMPTY_TITLE: &str = "No data in this project";

/// The width of the card with the starts.
const CARD_WIDTH_POINTS: f32 = 400.0;
/// The height of the card before it was drawn once: from then on it is as high as what it says, or scrolls where it has less.
const CARD_HEIGHT_POINTS: f32 = 368.0;
/// How strong the outline is drawn, of one.
const FAINT: f32 = 0.55;
/// The rows of the table in outline.
const ROWS: u8 = 6;
/// The columns of the table in outline.
const COLUMNS: u8 = 4;
/// The points of the curve in outline, over the plot's width and height.
const CURVE: [(f32, f32); 8] = [
    (0.0, 0.05),
    (0.08, 0.42),
    (0.18, 0.68),
    (0.32, 0.84),
    (0.5, 0.9),
    (0.68, 0.88),
    (0.84, 0.82),
    (1.0, 0.72),
];

/// Draws the outline and the starts into the room left; the start clicked.
pub(crate) fn ui(ui: &mut Ui) -> Option<Act> {
    let area = ui.available_rect_before_wrap();
    let tokens = Tokens::of_ui(ui);
    outline(ui.painter(), &tokens, area.shrink(tokens.space.l));
    let is_dragged_over = ui.input(|input| !input.raw.hovered_files.is_empty());
    if is_dragged_over {
        let edge = Stroke::new(tokens.stroke.thick, tokens.colors.focus);
        ui.painter().rect_stroke(area.shrink(tokens.space.s), tokens.radius.l, edge, StrokeKind::Inside);
    }
    let height = ui.data(|data| data.get_temp(height_id())).unwrap_or(CARD_HEIGHT_POINTS);
    let size = vec2(CARD_WIDTH_POINTS, height).min(area.size() - vec2(tokens.space.l, tokens.space.l));
    let card = Rect::from_center_size(area.center(), size);
    ui.scope_builder(UiBuilder::new().max_rect(card).layout(Layout::top_down(Align::Min)), card_ui)
        .inner
}

/// The card, its frame whole in the room it has: what the page is for, then the starts, a line each.
fn card_ui(ui: &mut Ui) -> Option<Act> {
    let tokens = Tokens::of_ui(ui);
    Frame::new()
        .fill(tokens.colors.surface)
        .stroke(Stroke::new(tokens.stroke.thin, tokens.colors.line_strong))
        .corner_radius(tokens.radius.l)
        .inner_margin(Margin::from(tokens.space.l))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let shown = egui::ScrollArea::vertical().id_salt("data.starts").show(ui, |ui| starts(ui, &tokens));
            keep_height(ui, shown.content_size.y + 2.0 * tokens.space.l);
            shown.inner
        })
        .inner
}

/// Where the height of the card is kept from one frame to the next.
fn height_id() -> egui::Id {
    egui::Id::new("data.starts.height")
}

/// Has the card be `height` high from the next frame on, whole points so that it does not flicker.
fn keep_height(ui: &Ui, height: f32) {
    let height = height.ceil();
    let before = ui.data(|data| data.get_temp::<f32>(height_id()));
    if before != Some(height) {
        ui.data_mut(|data| data.insert_temp(height_id(), height));
        ui.ctx().request_repaint();
    }
}

/// What the card says; the start clicked.
fn starts(ui: &mut Ui, tokens: &Tokens) -> Option<Act> {
    ui.set_width(ui.available_width());
    ui.label(egui::RichText::new(EMPTY_TITLE).font(tokens.type_scale.title.font_id()).color(tokens.colors.title));
    ui.muted_label(
        "Tables, pictures, files, scripts and notes are kept here with the recordings. A project or a sound dropped here opens; \
         any other file, and what Ctrl+V pastes, is taken in.",
    );
    let mut clicked = None;
    for act in Act::STARTS {
        ui.add_space(tokens.space.s);
        if ui.add(act.button(act.start())).clicked() {
            clicked = Some(act);
        }
        ui.muted_label(act.help());
    }
    if Act::STARTS.iter().any(|act| act.off().is_some()) {
        ui.add_space(tokens.space.s);
        ui.label("The hatched ones are not built yet. A table, a note or a script is written here: New.");
    }
    clicked
}

/// A table's tile as it will stand here, faint: a plot above, its rows below.
fn outline(painter: &Painter, tokens: &Tokens, area: Rect) {
    let line = Stroke::new(tokens.stroke.thin, tokens.colors.line_strong.gamma_multiply(FAINT));
    painter.rect_stroke(area, tokens.radius.m, line, StrokeKind::Inside);
    let split = area.top() + area.height() * 0.55;
    painter.hline(area.x_range(), split, line);
    let room = tokens.space.xl;
    let plot = Rect::from_min_max(area.min + vec2(room, room), pos2(area.right() - room, split - room));
    if !plot.is_positive() {
        return;
    }
    painter.line_segment([plot.left_top(), plot.left_bottom()], line);
    painter.line_segment([plot.left_bottom(), plot.right_bottom()], line);
    let at = |(x, y): (f32, f32)| -> Pos2 { pos2(plot.left() + x * plot.width(), plot.bottom() - y * plot.height()) };
    let curve = Stroke::new(tokens.stroke.thick, tokens.colors.accent.gamma_multiply(FAINT));
    painter.add(Shape::line(CURVE.into_iter().map(at).collect(), curve));
    rows(painter, tokens, Rect::from_min_max(pos2(area.left(), split), area.max), line);
}

/// The rows of the table in outline: a head, lines, and a bar where each value will stand.
fn rows(painter: &Painter, tokens: &Tokens, area: Rect, line: Stroke) {
    let (high, wide) = (area.height() / f32::from(ROWS), area.width() / f32::from(COLUMNS));
    for row in 0..ROWS {
        let top = area.top() + f32::from(row) * high;
        if row > 0 {
            painter.hline(area.x_range(), top, line);
        }
        for column in 0..COLUMNS {
            let left = area.left() + f32::from(column) * wide + tokens.space.m;
            let bar = Align2::LEFT_CENTER.anchor_size(pos2(left, top + high / 2.0), vec2(wide * 0.45, tokens.space.xs));
            painter.rect_filled(bar, tokens.radius.s, line.color);
        }
    }
}
