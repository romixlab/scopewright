//! "On the device itself": how the person set an input on the hardware, which the computer cannot read.

use crate::view::{Asked, View};
use egui::Ui;
use sw_record_ui::Input;

/// Draws the input's kind, the knob, +48 V, the pad and the note of the card of `view`; what the person asked of it.
// TODO(REC-9): the rows, taken from the settings fold of the audio panel
pub(crate) fn hardware(_ui: &mut Ui, _view: &View, _input: Input<'_>) -> Option<Asked> {
    None
}
