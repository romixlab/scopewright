//! The tracks of an input's next recording: one or a track each, the last ones or new ones.

use crate::model::Ask;
use crate::parts::Input;
use egui::Ui;

/// Draws how the next recording of `input` is laid out on tracks; the layout a click asks for.
// TODO(REC-5): without the channels, which the meter ticks, and in the words of the design
pub(crate) fn tracks(ui: &mut Ui, input: Input<'_>) -> Option<Ask> {
    let takes = input.source.takes.as_ref()?;
    let layout = sw_panels::take_layout(ui, takes, input.off)?;
    Some(Ask::LayOut(input.source.source.clone(), layout))
}
