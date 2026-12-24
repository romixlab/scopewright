//! What the parts share: rows of a name and its value, a label in a tone, names for screen readers and tests.

use egui::{Response, RichText, Ui, WidgetInfo, WidgetType};
use ve_theme::{Tokens, Tone};

/// Width of the names in a fold's rows, in points.
pub(crate) const NAME_WIDTH: f32 = 92.0;

/// Names the control `response` `name` for screen readers and tests.
pub(crate) fn name(response: &Response, kind: WidgetType, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), name));
}

/// A row of a fold: `name`, muted, in a column of its own, then what `value` draws, wrapped at the panel's edge.
pub(crate) fn row<R>(ui: &mut Ui, name: &str, value: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(NAME_WIDTH, ui.spacing().interact_size.y), egui::Sense::hover());
        let color = Tokens::of_ui(ui).colors.text_muted;
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            name,
            egui::TextStyle::Body.resolve(ui.style()),
            color,
        );
        ui.horizontal_wrapped(value).inner
    })
    .inner
}

/// `text` in the monospace face: numbers, ids, formats.
pub(crate) fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).monospace()
}

/// A label of `text` in `tone`'s ink, kept legible on the panel.
pub(crate) fn toned(ui: &mut Ui, tone: Tone, text: RichText) -> Response {
    let t = Tokens::of_ui(ui);
    let ink = t.legible(tone.ink(&t), ui.visuals().panel_fill);
    ui.label(text.color(ink))
}
