//! A project's own colour (PLAT-8): the default a session takes when it opens with none of its own, and
//! `session.set_colour`, which a tab's menu calls on the project it belongs to.

use crate::attaching;
use crate::commands::Commands;
use crate::compare;
use crate::process::Process;
use sw_api_types::{ProjectId, SessionId};
use sw_session_api::{ChangeKind, PROJECT_COLOURS_MAX, SessionError};
use sw_session_host::calls::{connection, invalid, tape_error};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_si::Index;
use ww_si::units::Entry;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

impl Commands {
    /// The colour of `project`'s open session; `None` for one closed, or with none of its own, for eventfull's
    /// lane heads and source badges (TRK-22).
    pub fn project_colour(&self, project: ProjectId) -> Option<Index<Entry, u8>> {
        compare::holder(&self.process, project).and_then(|session| session.colour())
    }
}

/// Gives session `id` colour `index`, refused past [`PROJECT_COLOURS_MAX`] or for no such session. An agent or a
/// script colours the project of the call alone.
pub(crate) fn set_colour(process: &Process, cx: &CallContext, (id, index): (SessionId, Index<Entry, u8>)) -> Reply<()> {
    attaching::own_alone(process, cx, id)?;
    if index.get() >= PROJECT_COLOURS_MAX.get() {
        return Err(invalid(1, "no such colour in the host's palette"));
    }
    let session = process
        .with_sessions(|sessions| sessions.get(id).cloned())
        .ok_or_else(|| invalid(0, "no such session"))?;
    session.change_tapes(|tapes| tapes.set_colour(index)).map_err(tape_error)?;
    process.acted(connection(cx), id);
    session.coloured.store(true, std::sync::atomic::Ordering::Release);
    process.note(ChangeKind::Sessions);
    Ok(())
}
