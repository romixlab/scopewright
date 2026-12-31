//! How wide a text is before it is drawn.

use egui::{TextStyle, Ui};

/// How wide `text` is in the font of a button on one line, in points.
pub(crate) fn button_text(ui: &Ui, text: &str) -> f32 {
    let font = TextStyle::Button.resolve(ui.style());
    ui.painter().layout_no_wrap(text.to_owned(), font, ui.visuals().text_color()).size().x
}
