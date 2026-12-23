//! The panel without an input: what to plug in, and why no sound card is listed.

use crate::model::Ask;
use egui::Ui;
use ve_theme::EmptyState;

/// What the empty panel says.
pub const NO_INPUT: &str = "No input yet";

/// Draws the empty panel; what the person asked for.
// TODO(REC-7): the privacy setting, a system without a backend, the web
pub(crate) fn empty(ui: &mut Ui) -> Option<Ask> {
    let text = "Plug in a sound card, a microphone or a Portwright: it shows here by itself.";
    let out = EmptyState::new(NO_INPUT).text(text).show(ui);
    debug_assert!(out.clicked.is_none(), "the empty panel offers no action");
    None
}
