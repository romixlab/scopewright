//! How a row of the list looks: the name and the value on one line, below it the age or the reason, and the difference
//! (TL-382).

use crate::words::{DASH, Note};
use egui::{Align2, Rect, Response, RichText, Role, Sense, TextStyle, TextWrapMode, Ui, WidgetInfo, WidgetText, pos2, vec2};
use ve_theme::{Tip, Tokens};

/// The part of the width a value may take beside its name.
const VALUE_PART: f32 = 0.6;

/// The room of the sign that folds the fields of a track out, in points.
const FOLD_POINTS: f32 = 14.0;

/// What a row says.
pub(crate) struct Look<'l> {
    pub(crate) name: &'l str,
    /// The value with its digits in place; `None` before it was read.
    pub(crate) value: Option<String>,
    pub(crate) note: Note,
    /// The difference to the second mark, where there is one.
    pub(crate) apart: Option<String>,
    /// The track is selected.
    pub(crate) is_selected: bool,
    /// Its lane is under the pointer in the timeline.
    pub(crate) is_lit: bool,
    /// Whether its fields are folded out under it; `None` for one with nothing to fold.
    pub(crate) fold: Option<bool>,
}

impl Look<'_> {
    /// What a screen reader calls the row: its words in the order they are read.
    fn label(&self) -> String {
        let value = self.value.as_deref().map(str::trim);
        let parts = [
            Some(self.name),
            value,
            Some(self.note.text.as_str()),
            self.apart.as_deref().map(str::trim),
        ];
        let parts: Vec<&str> = parts.into_iter().flatten().filter(|part| !part.is_empty()).collect();
        parts.join(", ")
    }

    /// Draws the row, `height` high, over the whole width.
    pub(crate) fn ui(&self, ui: &mut Ui, height: f32) -> Response {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
        let label = self.label();
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, self.is_selected, label.as_str()));
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let tokens = Tokens::of_ui(ui);
        let colors = &tokens.colors;
        let fill = match (self.is_selected, self.is_lit || response.hovered()) {
            (true, _) => Some(colors.selection),
            (false, true) => Some(colors.hover),
            (false, false) => None,
        };
        if let Some(fill) = fill {
            ui.painter().rect_filled(rect, tokens.radius.s, fill);
        }
        let mut inner = rect.shrink2(vec2(tokens.space.s, tokens.space.xs));
        if self.fold.is_some() {
            inner.min.x += FOLD_POINTS;
        }
        let value = self.value.as_deref().unwrap_or("…");
        let ink = if value == DASH { colors.text_muted } else { colors.text };
        let above = Line {
            left: (self.name, TextStyle::Body, colors.text),
            right: (value, TextStyle::Monospace, ink),
            part: VALUE_PART,
        };
        above.draw(ui, inner, Align2::LEFT_TOP);
        let ink = if self.note.is_late { colors.warn } else { colors.text_muted };
        let apart = self.apart.as_deref().unwrap_or_default();
        let below = Line {
            left: (&self.note.text, TextStyle::Small, ink),
            right: (apart, TextStyle::Monospace, colors.text_muted),
            part: 0.5,
        };
        below.draw(ui, inner, Align2::LEFT_BOTTOM);
        response
    }
}

/// Draws the button in the row at `rect`, over it, that folds the fields of the track `name` out, or in where they `are_open`;
/// whether it was clicked.
pub(crate) fn fold_button(ui: &Ui, rect: Rect, (name, are_open): (&str, bool)) -> bool {
    let tokens = Tokens::of_ui(ui);
    let button = Rect::from_min_size(rect.min, vec2(FOLD_POINTS + tokens.space.s, rect.height()));
    let response = ui.interact(button, ui.scope_id().with(("inspector.fold", name)), Sense::click());
    let label = format!("Fields of {name}");
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, are_open, label.as_str()));
    let ink = if response.hovered() {
        tokens.colors.text
    } else {
        tokens.colors.text_muted
    };
    let sign = if are_open { "⏷" } else { "⏵" };
    let font = TextStyle::Body.resolve(ui.style());
    ui.painter().text(button.center(), Align2::CENTER_CENTER, sign, font, ink);
    let does = "A click lists the fields of its items under it, or folds them away. Each can be dragged into a view.";
    Tip::new(label.as_str()).text(does).show(response).clicked()
}

/// How high a row is.
pub(crate) fn row_height(ui: &Ui) -> f32 {
    let line = |style| ui.text_style_height(&style);
    let above = line(TextStyle::Body).max(line(TextStyle::Monospace));
    let below = line(TextStyle::Small).max(line(TextStyle::Monospace));
    above + below + 2.0 * Tokens::of_ui(ui).space.xs
}

/// Two texts of one line: one from the left, and one that ends at the right, which goes first where both do not fit.
struct Line<'l> {
    left: (&'l str, TextStyle, egui::Color32),
    right: (&'l str, TextStyle, egui::Color32),
    /// The part of the width the right one may take.
    part: f32,
}

impl Line<'_> {
    /// Draws the line at the top or the bottom of `rect`, as `at` says.
    fn draw(self, ui: &Ui, rect: egui::Rect, at: Align2) {
        let y = at.pos_in_rect(&rect).y;
        let lay = |(text, style, ink): &(&str, TextStyle, egui::Color32), width: f32| {
            WidgetText::from(RichText::new(*text).color(*ink)).into_galley(ui, Some(TextWrapMode::Truncate), width, style.clone())
        };
        let right = lay(&self.right, rect.width() * self.part);
        let left = lay(&self.left, (rect.width() - right.size().x - Tokens::of_ui(ui).space.s).max(0.0));
        let top = |size: egui::Vec2| y - size.y * at.y().to_factor();
        ui.painter().galley(pos2(rect.left(), top(left.size())), left, self.left.2);
        let from = pos2(rect.right() - right.size().x, top(right.size()));
        ui.painter().galley(from, right, self.right.2);
    }
}
