//! The small controls the parts of the window share.

use egui::{Align, Id, Layout, Response, TextEdit, Ui, WidgetInfo, WidgetType, vec2};
use ve_theme::{Tip, Tokens};

/// Height of a row of controls, in points.
pub(super) fn row_height(ui: &Ui) -> f32 {
    ui.spacing().interact_size.y + Tokens::of_ui(ui).space.s
}

/// Draws `add` in a cell `width` points wide, whatever `add` takes of it.
pub(super) fn cell<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let size = vec2(width, row_height(ui));
    let cell = ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(size);
        ui.set_max_width(width);
        add(ui)
    });
    cell.inner
}

/// Names `response` for a screen reader and a test, where what it shows is not its name.
pub(super) fn name(response: &Response, kind: WidgetType, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), name));
}

/// A field of one line that changes its text with each key.
pub(super) struct Field<'a> {
    /// What tells it apart from the other fields of the window.
    pub id: (&'static str, usize),
    /// Its name.
    pub label: String,
    /// What it shows while empty.
    pub hint: &'static str,
    /// What its text is.
    pub about: &'a str,
    /// Its width, in points.
    pub width: f32,
    /// The most bytes its text has.
    pub bytes_max: usize,
    /// Why it is off.
    pub off: Option<&'static str>,
}

impl Field<'_> {
    /// The id its text is edited under.
    pub fn id(&self) -> Id {
        Id::new(self.id)
    }

    /// Shows `text`, with what would not show written out. Answers the text once it was changed; a longer one than it
    /// takes is not.
    pub fn show(self, ui: &mut Ui, text: &str) -> Option<String> {
        let id = self.id();
        let mut shown = sw_panels::shown(text);
        let edit = TextEdit::singleline(&mut shown)
            .id(id)
            .hint_text(self.hint)
            .char_limit(self.bytes_max)
            .desired_width(self.width);
        let response = ui.add_enabled(self.off.is_none(), edit);
        ui.ctx().accesskit_node_builder(id, |node| node.set_label(self.label.clone()));
        let is_changed = response.changed();
        Tip::new(self.label).text(self.about).off_because(self.off).show(response);
        (is_changed && shown.len() <= self.bytes_max).then_some(shown)
    }
}
