//! Whether the level of an input is fine, in words, and what was heard of it to say so.

use crate::drawn::Drawn;
use egui::Ui;
use sw_api::sw_session_api::{SourceInfoOwned, SourceReadingOwned};

/// What was heard of one input since the panel follows it: what its meter and its verdict draw from.
#[derive(Debug, Default)]
pub(crate) struct Heard {
    /// The last reading; `None` before the first.
    last: Option<SourceReadingOwned>,
}

impl Heard {
    /// Takes the next reading.
    // TODO(REC-3): the highest peak of the last 30 s, the samples over range until Clear
    pub(crate) fn take(&mut self, reading: SourceReadingOwned) {
        self.last = Some(reading);
    }

    /// The last reading.
    pub(crate) fn last(&self) -> Option<&SourceReadingOwned> {
        self.last.as_ref()
    }
}

/// Draws the line under the level of `source`; it keeps its height when it is empty.
// TODO(REC-3): the words, the advice that names the control, Clear
pub(crate) fn verdict(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) {
    let heard = drawn.view.heard.get(&crate::Key::of(&source.source)).and_then(Heard::last);
    let _control = heard.and_then(|_| drawn.parts.of(source)).map(|part| part.level_control(source));
    ui.label("");
}
