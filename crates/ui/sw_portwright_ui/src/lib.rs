//! Portwright's panels: power switches, the meter, plug state, USB Power Delivery offers, and the farm of many dongles.
//!
//! Each module is one panel, a widget kind of the app's layouts. [meter] is the one to copy from; `docs/wave.md`
//! walks through it.

mod board;
pub mod farm;
pub mod info;
pub mod inputs;
pub mod meter;
pub mod pd;
pub mod pins;
pub mod power;
pub mod settings;

/// The room of a value after its digits: the unit, and the sign of trouble that may follow.
pub(crate) const UNIT: f32 = 40.0;

/// The width of a part that has the rest of its row: all of it but `beside`, the room of the value after it, and never
/// under `least`, where the row is cut.
pub(crate) fn rest(ui: &egui::Ui, least: f32, beside: f32) -> f32 {
    (ui.available_width() - beside - ui.spacing().item_spacing.x).max(least)
}

/// Draws `body` in the width there is: what reaches past it does not make the rows below wider.
pub(crate) fn within<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let room = ui.available_rect_before_wrap();
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room));
    let done = body(&mut inner);
    let used = egui::vec2(room.width(), inner.min_rect().height());
    ui.allocate_rect(egui::Rect::from_min_size(room.min, used), egui::Sense::hover());
    done
}
