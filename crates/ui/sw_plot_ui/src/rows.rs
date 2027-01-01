//! How wide a text is before it is drawn.

use egui::{TextStyle, Ui};

/// How wide `text` is in the font of a button on one line, in points.
pub(crate) fn button_text(ui: &Ui, text: &str) -> f32 {
    width(ui, text, &TextStyle::Button)
}

/// How wide `text` is in the font of a label on one line, in points.
pub(crate) fn label_text(ui: &Ui, text: &str) -> f32 {
    width(ui, text, &TextStyle::Body)
}

fn width(ui: &Ui, text: &str, style: &TextStyle) -> f32 {
    let font = style.resolve(ui.style());
    ui.painter().layout_no_wrap(text.to_owned(), font, ui.visuals().text_color()).size().x
}
