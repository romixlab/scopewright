//! What an engineer asks of a sound card: block, clock, counters, formats tried, driver and ids.

use crate::view::{Asked, View};
use egui::Ui;
use sw_record_ui::Input;

/// Draws the technical details of the card of `view`; what the person asked of it.
// TODO(REC-11): the rows, taken from the folds of the audio panel
pub(crate) fn details(_ui: &mut Ui, _view: &View, _input: Input<'_>) -> Option<Asked> {
    None
}
