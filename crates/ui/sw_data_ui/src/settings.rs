//! The settings a project may set, as the group Settings lists them while the project sets none.

use crate::row;
use egui::Ui;
use sw_settings::project_keys;
use ve_theme::Tip;

/// Lists each key a project may set, faint, with what it is for.
pub(crate) fn keys(ui: &mut Ui) {
    for key in project_keys::all() {
        let line = row::faint(ui, key);
        Tip::new(key)
            .text("A project may set this for all who open it. This one does not, so each person's own value holds.")
            .show(line);
    }
}
