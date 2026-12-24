//! The level of an input, a bar per channel on the input's scale, each with the tick that records the channel.

use crate::drawn::Drawn;
use crate::model::Ask;
use egui::Ui;
use sw_api::sw_session_api::SourceInfoOwned;

/// How large a level is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Size {
    /// In a row of the list.
    Row,
    /// Beside the list, with the scale's numbers (REC-8).
    Large,
}

/// Draws the level of `source` in `size` from what was heard of it; a tick asks to lay out its channels.
// TODO(REC-2): the bars; nothing is drawn yet
pub(crate) fn meter(_ui: &mut Ui, _drawn: &mut Drawn<'_>, _source: &SourceInfoOwned, size: Size) -> Option<Ask> {
    match size {
        Size::Row | Size::Large => None,
    }
}
