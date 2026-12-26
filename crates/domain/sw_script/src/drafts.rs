//! What a person typed into the scripts of the open sessions and did not save yet (SCR-1): closing or moving the tile, or
//! loading another layout, loses none of it, and it counts as unsaved work of the project.

use crate::lock::locked;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use sw_api_types::SessionId;
use sw_script_api::{ScriptId, ScriptTextOwned};

/// A text the person typed, and the script it was made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptDraft {
    /// The script as the project held it when the person began to type.
    pub base: ScriptTextOwned,
    /// The text as it is now. It is longer than a script may be until the person shortens it.
    pub text: String,
}

impl ScriptDraft {
    /// Whether it differs from the script it was made from.
    #[must_use]
    pub fn is_unsaved(&self) -> bool {
        self.text != self.base.text.as_str()
    }
}

/// The typed texts of all sessions, one per script at most. One that was saved stays: a tile that shows it takes from it
/// what the save made of it.
#[derive(Default)]
pub struct Drafts(Mutex<HashMap<(SessionId, ScriptId), Arc<ScriptDraft>>>);

impl Drafts {
    /// What was typed into `script` of `session` last.
    pub fn of(&self, session: SessionId, script: ScriptId) -> Option<Arc<ScriptDraft>> {
        locked(&self.0).get(&(session, script)).cloned()
    }

    /// Keeps `draft` as what was typed into `script` of `session`.
    pub fn keep(&self, session: SessionId, script: ScriptId, draft: Arc<ScriptDraft>) {
        locked(&self.0).insert((session, script), draft);
    }

    /// Whether `session` has a typed text that is not saved.
    pub fn has_unsaved(&self, session: SessionId) -> bool {
        !self.unsaved(session).is_empty()
    }

    /// The typed texts of `session` that are not saved.
    pub fn unsaved(&self, session: SessionId) -> Vec<Arc<ScriptDraft>> {
        let kept = locked(&self.0);
        let here = kept.iter().filter(|((of, _), draft)| *of == session && draft.is_unsaved());
        here.map(|(_, draft)| draft.clone()).collect()
    }

    /// `draft` was kept in the project as `now`; what the person typed since goes on from there.
    pub fn kept_as(&self, session: SessionId, draft: &Arc<ScriptDraft>, now: ScriptTextOwned) {
        let mut kept = locked(&self.0);
        let key = (session, draft.base.info.script);
        let Some(newest) = kept.get(&key) else { return };
        let text = if Arc::ptr_eq(newest, draft) {
            now.text.to_string()
        } else {
            newest.text.clone()
        };
        kept.insert(key, Arc::new(ScriptDraft { base: now, text }));
    }

    /// Drops those of `session`, whose project closed.
    pub fn forget(&self, session: SessionId) {
        locked(&self.0).retain(|(of, _), _| *of != session);
    }
}
