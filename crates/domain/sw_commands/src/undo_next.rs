//! What the person's next undo and redo take back, and what they step over (DATA-12). The menu that names them reads it
//! here, and the commands choose by the same list.

use crate::commands::Commands;
use crate::process::Process;
use sw_api_types::eventfull_core::{Actor, EntryRef, UndoKind, UndoKinds, UndoStep};
use sw_api_types::{ActorKind, SessionId};
use sw_capture::eventfull_store::Store;
use sw_entries::EditTold;
use sw_session_host::lock::locked;
use sw_settings::EditKind;
use ww_si::Count;
use ww_si::units::Entry;

/// Most edits stepped over that are told by name.
const OVER_TOLD_MAX: usize = 10;

/// The next undo or redo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextStep {
    /// The edit it takes back, or does again.
    pub edit: EditTold,
    /// The newest edits that it steps over, the newest first.
    pub over: Vec<EditTold>,
    /// How many older ones it steps over too.
    pub over_older: Count<Entry, u64>,
}

/// The next undo and the next redo of the person; each `None` where there is none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NextSteps {
    /// The next undo.
    pub undo: Option<NextStep>,
    /// The next redo.
    pub redo: Option<NextStep>,
}

/// The kinds of edits that undo and redo of a caller of `kind` step over in `session`: the person's own choice, and nothing
/// for an agent or a script.
pub(crate) fn stepped_over(process: &Process, session: SessionId, kind: ActorKind) -> UndoKinds {
    if kind != ActorKind::Person {
        return UndoKinds::NONE;
    }
    let settings = locked(&process.settings).settings_of(session);
    settings.undo.step_over.iter().copied().map(kind_of).collect()
}

fn kind_of(kind: EditKind) -> UndoKind {
    match kind {
        EditKind::Settings => UndoKind::Settings,
        EditKind::Data => UndoKind::Data,
        EditKind::Scripts => UndoKind::Scripts,
        EditKind::Notes => UndoKind::Notes,
        EditKind::Timeline => UndoKind::Timeline,
    }
}

fn told(store: &Store, step: UndoStep) -> NextStep {
    let older = step.stepped_over.len().saturating_sub(OVER_TOLD_MAX);
    let over = step.stepped_over.iter().take(OVER_TOLD_MAX).map(|at| sw_entries::told(store, *at)).collect();
    NextStep {
        edit: sw_entries::told(store, step.edit),
        over,
        over_older: Count::new(older as u64),
    }
}

impl Commands {
    /// What this handle's caller undoes and does again next in `session`; nothing for a session that is closed. It reads
    /// the project in memory alone, and [Self::edits_made] says when to read it again.
    pub fn next_steps(&self, session: SessionId) -> NextSteps {
        let Some(of) = self.process.with_sessions(|sessions| sessions.get(session).cloned()) else {
            return NextSteps::default();
        };
        let Ok(me) = self.process.actors.me(self.caller) else {
            return NextSteps::default();
        };
        let over = stepped_over(&self.process, session, me.kind);
        let store = of.tapes().captures().store().clone();
        // the choice goes by the actor's id alone
        let actor = Actor { id: me.id, session: 0 };
        NextSteps {
            undo: store.undo_next_by(actor, over).map(|step| told(&store, step)),
            redo: store.redo_next_by(actor, over).map(|step| told(&store, step)),
        }
    }

    /// Counts the edits of the project of `session`: another number says that its next undo may be another. 0 for a session
    /// that is closed.
    pub fn edits_made(&self, session: SessionId) -> u64 {
        let of = self.process.with_sessions(|sessions| sessions.get(session).cloned());
        of.map_or(0, |session| session.tapes().captures().store().project().version())
    }

    /// What the edit `entry` of the project of `session` did, when and by whom; `None` for a session that is closed.
    pub fn edit_told(&self, session: SessionId, entry: EntryRef) -> Option<EditTold> {
        let of = self.process.with_sessions(|sessions| sessions.get(session).cloned())?;
        let store = of.tapes().captures().store().clone();
        Some(sw_entries::told(&store, entry))
    }
}
