//! What is wrong with a sound card that only the card tells, as lines of the Record panel.

use crate::view::{Asked, View};
use sw_record_ui::Trouble;

/// The trouble of the card of `view`, the worst first.
// TODO(REC-12): from its notices, those that touch the recording alone
pub(crate) fn trouble(_view: &View) -> Vec<Trouble> {
    Vec::new()
}

/// What `action` of a line of [trouble] asks of the card of `view`.
// TODO(REC-12): each action the lines name
pub(crate) fn act(_view: &View, _action: &'static str) -> Option<Asked> {
    None
}
