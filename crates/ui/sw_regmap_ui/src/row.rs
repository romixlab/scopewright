//! One row of a panel: its name in a column all rows share, then its controls on one line of one height.

use egui::{Align, Layout, Ui, vec2};
use ve_theme::{Tip, UiExt as _};

/// Width of the column of the names, in points.
const NAMES_WIDTH: f32 = 72.0;
/// Height of a row, in points: that of a row of segments, the highest control.
const HEIGHT: f32 = 28.0;

/// Draws the row `name`, what it is being `about` in its tooltip, and the controls that `add` adds. Controls that do
/// not fit go on below the first of them, never below the name.
pub fn labelled_row<R>(ui: &mut Ui, (name, about): (&str, &str), add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_top(|ui| {
        let room = vec2(NAMES_WIDTH, HEIGHT);
        let name_in = |ui: &mut Ui| {
            ui.set_min_size(room);
            ui.muted_label(name)
        };
        let label = ui.allocate_ui_with_layout(room, Layout::left_to_right(Align::Center), name_in).inner;
        Tip::new(name).text(about).show(label);
        control_row(ui, add)
    })
    .inner
}

/// Draws the controls that `add` adds on one line, each at half the height of the highest. Those that do not fit go on
/// below.
pub fn control_row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let room = vec2(ui.available_size_before_wrap().x, HEIGHT);
    let row = Layout::left_to_right(Align::Center).with_main_wrap(true);
    ui.allocate_ui_with_layout(room, row, add).inner
}
