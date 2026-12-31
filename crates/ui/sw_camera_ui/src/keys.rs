//! The two keys that step from frame to frame, and which of the Camera views of a window takes them.

use egui::{Id, Key, KeyboardShortcut, Modifiers, Ui};
use sw_camera_api::FrameStep;

/// The key that goes a frame back.
pub(crate) const BACK: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::Comma);
/// The key that goes a frame on.
pub(crate) const FORWARD: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::Period);

/// The view of a window that the keys go to: the one last under the pointer, while it is drawn.
#[derive(Clone, Copy)]
struct Taker {
    view: Id,
    /// The pass it was last drawn in.
    drawn: u64,
}

/// The step a key of this frame asks the view in `ui` for. `None` while a person types, or where another view has the keys.
pub(crate) fn step(ui: &Ui) -> Option<FrameStep> {
    if !takes(ui) || ui.ctx().egui_wants_keyboard_input() {
        return None;
    }
    ui.input_mut(|input| {
        if input.consume_shortcut(&BACK) {
            Some(FrameStep::Back)
        } else {
            input.consume_shortcut(&FORWARD).then_some(FrameStep::Forward)
        }
    })
}

/// Whether the keys go to the view in `ui`.
fn takes(ui: &Ui) -> bool {
    let (view, now) = (ui.scope_id(), ui.ctx().cumulative_pass_nr());
    let is_under = ui.rect_contains_pointer(ui.max_rect());
    let at = Id::unique(("sw_camera_ui::keys", ui.ctx().viewport_id()));
    ui.data_mut(|data| {
        let taker = data.get_temp::<Taker>(at);
        let is_mine = is_under || taker.is_none_or(|taker| taker.view == view || taker.drawn + 1 < now);
        if is_mine {
            data.insert_temp(at, Taker { view, drawn: now });
        }
        is_mine
    })
}
