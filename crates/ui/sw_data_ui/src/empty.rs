//! The page of a project without entries: one sentence and the ways in.

use egui::Ui;
use ve_theme::EmptyState;

/// What the page of a project without entries says first.
pub const EMPTY_TITLE: &str = "No data in this project";

/// Draws the empty page into the room left.
pub(crate) fn ui(ui: &mut Ui) {
    let shown = EmptyState::new(EMPTY_TITLE)
        .text("Pictures, notes, tables and scripts of a project show here. Drop a file on this page to take it in.")
        .show(ui);
    debug_assert!(shown.clicked.is_none(), "the empty page has no action of its own");
}
