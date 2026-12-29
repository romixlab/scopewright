//! Rows that go on in the next line where a tile is narrow.
//!
//! egui wraps a row between widgets, and never between several that lie in a `horizontal` of their own, nor before a slider:
//! such a part widens the tile. So its width is said before it is drawn.

use egui::{FontId, TextStyle, Ui};

/// How wide `text` is in the font of a button, in points.
pub(crate) fn button_text(ui: &Ui, text: &str) -> f32 {
    text_width(ui, text, TextStyle::Button.resolve(ui.style()))
}

/// How wide `text` is in `font` on one line, in points.
pub(crate) fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font, ui.visuals().text_color()).size().x
}

/// Goes to the next line of a wrapped row where the next part, `width` points wide, has no room in this one. The first of a
/// line stays: there is no more room in another.
pub(crate) fn make_room(ui: &mut Ui, width: f32) {
    let is_first = ui.cursor().left() <= ui.max_rect().left();
    if !is_first && ui.available_size_before_wrap().x < width {
        ui.end_row();
    }
}
