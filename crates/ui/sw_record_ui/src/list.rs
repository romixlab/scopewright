//! The list of inputs, grouped by device.

use crate::drawn::Drawn;
use crate::model::Ask;
use crate::row;
use egui::Ui;

/// Draws every input under the name of its device; what the person asked for.
// TODO(REC-1): folds that stay, ticked inputs under a folded device, "Settings and states"
pub(crate) fn list(ui: &mut Ui, drawn: &mut Drawn<'_>) -> Option<Ask> {
    let shown = drawn.shown;
    let mut ask = None;
    let mut role = "";
    for source in &shown.sources {
        let of = source.source.role.0.as_str();
        if of != role {
            role = of;
            ui.strong(role).on_hover_text("The device these inputs belong to");
        }
        let asked = ui.push_id((of, source.source.path.as_str()), |ui| row::row(ui, drawn, source)).inner;
        ask = ask.or(asked);
    }
    ask
}
