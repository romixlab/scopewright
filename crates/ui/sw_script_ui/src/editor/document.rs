//! What the editor edits: a script, or the layout as text.

use crate::view::{Fault, ScriptView};
use sw_script_api::ScriptUse;

/// A text in the editor, with what is wrong with it.
pub(crate) trait Document {
    /// The name of the text to a screen reader and to a test.
    fn name(&self) -> &'static str;

    /// The text.
    fn text(&self) -> &str;

    /// The text for the editor to change; [Document::edited] follows a change.
    fn text_mut(&mut self) -> &mut String;

    /// Takes that the person changed the text.
    fn edited(&mut self) {}

    /// What is wrong with the text shown.
    fn faults(&self) -> Vec<Fault>;

    /// What the script is for, whose commands are offered while it is written; `None` for a text without commands.
    fn used_as(&self) -> Option<ScriptUse> {
        None
    }

    /// The lines another writer changed, from 1.
    fn changed_lines(&self) -> Vec<u32> {
        Vec::new()
    }

    /// The line that runs, from 1.
    fn running_line(&self) -> Option<u32> {
        None
    }
}

impl Document for ScriptView {
    fn name(&self) -> &'static str {
        "Script text"
    }

    fn text(&self) -> &str {
        self.text()
    }

    fn text_mut(&mut self) -> &mut String {
        self.text_mut()
    }

    fn edited(&mut self) {
        self.accept();
    }

    fn faults(&self) -> Vec<Fault> {
        self.faults()
    }

    fn used_as(&self) -> Option<ScriptUse> {
        Some(self.info().used_as)
    }

    fn changed_lines(&self) -> Vec<u32> {
        self.changed().into_iter().flat_map(|changed| changed.lines.iter().copied()).collect()
    }

    fn running_line(&self) -> Option<u32> {
        self.running_line()
    }
}
