//! What the person typed into a script and did not save yet (SCR-1), kept with the session: closing or moving the tile,
//! or loading another layout, loses none of it, and it counts as unsaved work of the project.
//!
//! No command of the API reads or writes a draft: it is the person's own half-written text, as the text in any other
//! field of the window is. A save of the project by the person writes it into the script; a save by an agent leaves it.

use super::{Reply, ScriptsArea};
use crate::Commands;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorKind, SessionId};
use sw_items::project_script::ScriptPurpose;
use sw_script::{Store, store};
use sw_script_api::{SCRIPT_NAME_MAX, SCRIPT_TEXT_MAX, SCRIPTS_MAX, ScriptId, ScriptTextOwned, ScriptsError, TextChangeOwned};
use sw_session_api::{ChangeKind, SessionError};
use sw_session_host::calls::{connection, wrong_state};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// What the name of a script says that holds a typed text whose script another writer changed or removed.
const TYPED: &str = "typed text";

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
pub(crate) struct Drafts(Mutex<HashMap<(SessionId, ScriptId), Arc<ScriptDraft>>>);

impl Drafts {
    /// Whether `session` has a typed text that is not saved.
    pub(crate) fn has_unsaved(&self, session: SessionId) -> bool {
        !self.unsaved(session).is_empty()
    }

    /// The typed texts of `session` that are not saved.
    fn unsaved(&self, session: SessionId) -> Vec<Arc<ScriptDraft>> {
        let kept = locked(&self.0);
        let here = kept.iter().filter(|((of, _), draft)| *of == session && draft.is_unsaved());
        here.map(|(_, draft)| draft.clone()).collect()
    }

    /// `draft` was kept in the project as `now`; what the person typed since goes on from there.
    fn kept_as(&self, session: SessionId, draft: &Arc<ScriptDraft>, now: ScriptTextOwned) {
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
    pub(super) fn forget(&self, session: SessionId) {
        locked(&self.0).retain(|(of, _), _| *of != session);
    }
}

impl Commands {
    /// What the person typed into `script` of `session` last, also once it is saved ([ScriptDraft::is_unsaved]).
    pub fn script_draft(&self, session: SessionId, script: ScriptId) -> Option<Arc<ScriptDraft>> {
        locked(&self.process.scripts.drafts.0).get(&(session, script)).cloned()
    }

    /// Keeps `draft` as what the person typed into `script` of `session`. A session that is not open keeps none.
    pub fn keep_script_draft(&self, session: SessionId, script: ScriptId, draft: Arc<ScriptDraft>) {
        let Some(session) = self.process.with_sessions(|sessions| sessions.get(session).cloned()) else {
            return;
        };
        let drafts = &self.process.scripts.drafts;
        let was_unsaved = drafts.has_unsaved(session.id);
        locked(&drafts.0).insert((session.id, script), draft);
        if was_unsaved != drafts.has_unsaved(session.id) {
            // its tab says whether it has unsaved work
            session.note(ChangeKind::Sessions);
        }
    }
}

impl ScriptsArea<'_> {
    /// Writes what the person typed into the scripts of their project, before they save it. A text whose script changed
    /// or went meanwhile gets a script of its own, so nothing is overwritten.
    pub(crate) async fn save_drafts(&self, cx: &CallContext) -> Result<(), CallError<SessionError>> {
        let is_person = self.process.actors.me(connection(cx)).is_ok_and(|actor| actor.kind == ActorKind::Person);
        if !is_person {
            return Ok(());
        }
        let session = self.session(cx)?;
        let drafts = &self.process.scripts.drafts;
        for draft in drafts.unsaved(session) {
            let now = self.save_draft(cx, &draft).await.map_err(|why| {
                let name = draft.base.info.name.as_str();
                wrong_state(&format!("the text typed into the script `{name}` cannot be saved: {why}"))
            })?;
            drafts.kept_as(session, &draft, now);
        }
        Ok(())
    }

    /// Writes `draft` into its script, or into a new one; the script it was made from as it is then.
    async fn save_draft(&self, cx: &CallContext, draft: &ScriptDraft) -> Result<ScriptTextOwned, String> {
        let text = MaxLen::<String, SCRIPT_TEXT_MAX>::new(draft.text.clone()).map_err(|too_long| too_long.to_string())?;
        let ScriptTextOwned { info, .. } = &draft.base;
        let change = TextChangeOwned::Whole(text.clone());
        match self.write_text(cx, |store: &Store| store.edited(info.script, info.revision, &change)).await {
            Ok((_, revision)) => {
                let mut info = info.clone();
                info.revision = revision;
                Ok(ScriptTextOwned { info, text })
            }
            Err(CallError::Api(ScriptsError::Changed { .. } | ScriptsError::UnknownScript)) => {
                self.save_copy(cx, draft, &text).await.map_err(|error| error.to_string())?;
                Ok(draft.base.clone())
            }
            Err(error) => Err(error.to_string()),
        }
    }

    /// Makes a script of its own of `text`, the one of `draft`, under the first name that is free.
    async fn save_copy(&self, cx: &CallContext, draft: &ScriptDraft, text: &MaxLen<String, SCRIPT_TEXT_MAX>) -> Reply<()> {
        let purpose = store::purpose(draft.base.info.used_as).unwrap_or(ScriptPurpose::Program);
        for number in 1..=SCRIPTS_MAX {
            let name = copy_name(&draft.base.info.name, number);
            match self.write_text(cx, |store: &Store| store.created(name.clone(), purpose, text.clone())).await {
                Err(CallError::Api(ScriptsError::NameTaken)) => {}
                made => return made.map(drop),
            }
        }
        Err(CallError::Api(ScriptsError::NameTaken))
    }
}

/// The name of the script that holds what was typed into `name`, the `number`th one tried, from 1.
fn copy_name(name: &str, number: usize) -> MaxLen<String, SCRIPT_NAME_MAX> {
    let end = if number == 1 {
        format!(", {TYPED}")
    } else {
        format!(", {TYPED} {number}")
    };
    let mut room = SCRIPT_NAME_MAX.saturating_sub(end.len()).min(name.len());
    while !name.is_char_boundary(room) {
        room -= 1;
    }
    MaxLen::new(format!("{}{end}", &name[..room])).expect("the name was cut to its room")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_name_is_cut_for_its_copy() {
        let name = copy_name(&"ä".repeat(SCRIPT_NAME_MAX), 12);
        assert!(name.len() <= SCRIPT_NAME_MAX && name.ends_with("ä, typed text 12"), "{name:?}");
    }
}
