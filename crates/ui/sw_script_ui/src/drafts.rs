//! What the person types, kept with the session ([ScriptDraft]) while the tile draws it. So a tile that closes, moves or
//! is drawn anew by another layout loses nothing, and two tiles of one script show one text.

use crate::view::ScriptView;
use std::sync::Arc;
use sw_commands::{Commands, ScriptDraft};

/// The typed text as the tile last saw it in the session.
#[derive(Default)]
pub(crate) struct Typed(Option<Arc<ScriptDraft>>);

/// What became of the typed text since the last frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Since {
    /// The view shows it.
    Shown,
    /// Its project closed, and it went with it.
    Gone,
}

impl Typed {
    /// Shows in `view` what another tile typed, or what a save of the project kept, since the last frame.
    pub(crate) fn before(&mut self, view: &mut ScriptView, commands: &Commands) -> Since {
        match (commands.script_draft(commands.focused(), view.script()), &self.0) {
            (None, None) => Since::Shown,
            (None, Some(_)) => {
                self.0 = None;
                Since::Gone
            }
            (Some(now), Some(known)) if Arc::ptr_eq(&now, known) => Since::Shown,
            (Some(now), _) => {
                // one that was saved says nothing to a tile that read the script since
                if now.is_unsaved() || self.0.is_some() {
                    view.typed(&now);
                }
                self.0 = Some(now);
                Since::Shown
            }
        }
    }

    /// Keeps what the person typed into `view` this frame.
    pub(crate) fn after(&mut self, view: &ScriptView, commands: &Commands) {
        let is_kept = match &self.0 {
            Some(known) => known.text == view.text() && known.base.info.revision == view.kept().info.revision,
            None => !view.is_edited(),
        };
        if is_kept {
            return;
        }
        let draft = Arc::new(ScriptDraft { base: view.kept().clone(), text: view.text().to_owned() });
        commands.keep_script_draft(commands.focused(), view.script(), draft.clone());
        self.0 = Some(draft);
    }
}
