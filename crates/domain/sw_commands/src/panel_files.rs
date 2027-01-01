//! What the person allowed the panels of a project's files to set (DEV-41), kept on this PC beside what they agreed
//! that play starts, and never in a project: a project that came with a panel brings no permission for it.
//!
//! These are no commands of the API on purpose. Only the window asks the person, so no agent and no script allows a
//! panel.

use crate::commands::Commands;
use sw_scripts::ScriptsArea;

impl Commands {
    /// Whether the person allowed `part` in the project shown: a panel with the list of what it sets.
    pub fn has_allowed_panel(&self, part: &str) -> bool {
        ScriptsArea::new(&self.process).has_agreed(&self.shown(), part)
    }

    /// Remembers that the person allowed `parts` in the project shown.
    pub async fn allow_panel(&self, parts: &[String]) {
        let session = self.shown();
        ScriptsArea::new(&self.process).agree_to(&session, parts).await;
    }
}
