//! The gain in the computer and the mute of a sound card, and which control sets its level.

use crate::view::{Asked, View};
use egui::Ui;
use sw_record_ui::{Input, LevelControl};

/// Draws the gain and the mute of the card of `view`; what the person asked of it.
// TODO(REC-10): the slider, Set to 0 dB, Mute
pub(crate) fn gain(_ui: &mut Ui, _view: &View, _input: Input<'_>) -> Option<Asked> {
    None
}

/// What sets the level of the card of `view`.
// TODO(REC-10): from its set-up, else from what is known of the card
pub(crate) fn control(_view: &View) -> LevelControl {
    LevelControl::Unknown
}
