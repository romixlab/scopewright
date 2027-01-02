//! Edits of the project that a view makes for its person without a command of the API: what the timeline's own menu changes
//! (TL-384).

use crate::commands::Commands;
use sw_api_types::EntryRef;
use sw_api_types::eventfull_core::PathEditOwned;
use sw_capture::Actor;
use sw_capture::eventfull_store::{Refused, StoreError};
use sw_session::{Doer, Editor};
use sw_session_api::ChangeKind;

/// Why an edit of a caller that left is refused.
const GONE: &str = "the session does not know this window any more";

impl Commands {
    /// Makes `edit` of a path in the project shown, as this handle's caller: an undo of theirs takes it back, and the project
    /// counts it as unsaved.
    ///
    /// # Errors
    ///
    /// When the caller is not known any more, or the project refuses the edit, as one of a value that changed since.
    pub fn edit_path(&self, edit: PathEditOwned) -> Result<EntryRef, StoreError> {
        let session = self.shown();
        let me = self.process.actors.me(self.caller);
        let me = me.map_err(|_unknown| StoreError::Refused(Refused::Vetoed { why: GONE }))?;
        let who = session.who_is(me.id);
        let doer = Doer { name: &who.name, kind: who.kind };
        let by = Editor { actor: who.id, doer, now: session.clock.now() };
        let entry = session.change_tapes(|tapes| tapes.edit_paths(by, vec![edit]))?;
        session.note(ChangeKind::Data);
        Ok(entry)
    }

    /// Who this handle's caller is in the store of the project shown, for what the timeline writes there by itself (REC-27): an undo
    /// of theirs takes it back. `None` once the caller is not known any more.
    pub fn timeline_actor(&self) -> Option<Actor> {
        let me = self.process.actors.me(self.caller).ok()?;
        Some(Actor { id: me.id, ..self.shown().tapes().captures().actor() })
    }

    /// Tells those who follow the session shown that the timeline made `entry` in its store, such as a stretch kept in the menu of a
    /// lane's head (REC-27), and counts it among the unsaved changes.
    pub fn made_on_timeline(&self, entry: EntryRef) {
        let session = self.shown();
        if let EntryRef::Project(made) = entry {
            let who = self.process.actors.me(self.caller).ok().map(|me| session.who_is(me.id));
            session.change_tapes(|tapes| {
                tapes.note_unsaved(made);
                if let Some(who) = &who {
                    let doer = Doer { name: &who.name, kind: who.kind };
                    // the project then shows their name with the entry
                    tapes.writes_as(Editor { actor: who.id, doer, now: session.clock.now() });
                }
            });
        }
        session.note(ChangeKind::Entry(entry));
    }
}
