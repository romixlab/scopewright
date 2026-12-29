//! What a click further down the Inspector's place opens or refuses comes into sight at its top (DATA-1).

use egui::text_edit::TextEditState;
use egui::{Align, Id, Pos2, Rect, Ui};

/// What is brought into sight.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reveal {
    /// The form that just opened, the cursor in its first field.
    Opened,
    /// Why a click did nothing; the cursor stays where it is.
    Refused,
}

/// The id of the field `label` of the form drawn in `ui`.
pub(super) fn field_id(ui: &Ui, label: &'static str) -> Id {
    ui.make_persistent_id(("sw_data_ui.edit", label))
}

/// Puts the cursor in the field `label` of a form that just opened, at the end of what it holds, wherever it stood in the
/// form before.
pub(super) fn take_cursor(ui: &Ui, reveal: Option<Reveal>, label: Option<&'static str>) {
    let (Some(Reveal::Opened), Some(label)) = (reveal, label) else {
        return;
    };
    let id = field_id(ui, label);
    TextEditState::default().store(ui.ctx(), id);
    ui.memory_mut(|memory| memory.request_focus(id));
}

/// Scrolls to what was drawn in `ui` since `top`, where there is something to reveal.
pub(super) fn scroll(ui: &Ui, reveal: Option<Reveal>, top: Pos2) {
    if reveal.is_some() {
        ui.scroll_to_rect(Rect::from_min_max(top, ui.min_rect().max), Some(Align::TOP));
    }
}
