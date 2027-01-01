//! `session.reset_demo`: the shipped scripts of the demo brought back into it (SCR-13).
//!
//! Each step is an edit of the caller, so undo takes it back. Tracks, comments and scripts of the person's own stay.

use crate::commands::Commands;
use crate::demo::{tour_entries, tour_scripts};
use crate::edits::Args;
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{SessionId, SessionTime, TargetOwned, TimeRange};
use sw_items::script_entry::ScriptEntryOwned;
use sw_session::EntryEdit;
use sw_session_api::{ChangeKind, SessionError};
use sw_session_host::calls::{connection, wrong_state};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// Why a session has nothing to reset; an answer about the state holds 64 bytes of text.
const NO_TOUR: &str = "no demo of scripts is open here: start.script_tour opens one";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Brings the shipped scripts and their places back into the demo the caller of `cx` is on.
pub(crate) async fn reset(process: &Arc<Process>, cx: &CallContext) -> Reply<()> {
    let session = process.session(cx)?;
    let me = process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    let from = tour_of(&session).ok_or_else(|| wrong_state(NO_TOUR))?;
    // the scripts first: an entry of the timeline names one
    put_scripts(&session, cx)?;
    for (range, entry) in tour_entries(from) {
        put_entry(&session, cx, (range, &entry))?;
    }
    session.note(ChangeKind::Data);
    sw_scripts::project_changed(&**process, &session, me.id).await;
    Ok(())
}

/// Where the tour of the demo in `session` begins; `None` for another project, and for a demo without one.
fn tour_of(session: &Session) -> Option<SessionTime> {
    session.tour_from.get().copied().filter(|_| session.is_demo.load(Ordering::Acquire))
}

/// Puts the shipped scripts back that are not as they came.
fn put_scripts(session: &Session, cx: &CallContext) -> Reply<()> {
    let scripts = tour_scripts();
    if session.tapes().has_scripts(&scripts) {
        return Ok(());
    }
    let put = session.edit(cx, Args::FIRST, |tapes, by| tapes.restore_scripts(by, &scripts), |_| None);
    put.map(drop)
}

/// Puts `entry` back over `range` when the timeline has no such entry: the one of its script there is, else a new one.
fn put_entry(session: &Session, cx: &CallContext, (range, entry): (TimeRange, &ScriptEntryOwned)) -> Reply<()> {
    let shown = session.tapes().entries();
    let mut of_script = shown.iter().filter(|shown| shown.entry.script == entry.script);
    if of_script
        .clone()
        .any(|shown| shown.entry == *entry && shown.range == Some(range) && shown.track.is_none())
    {
        return Ok(());
    }
    let to = TargetOwned::Range(range);
    match of_script.next() {
        Some(shown) => {
            let edit = EntryEdit { entry: Some(entry.clone()), to: Some(to), source: Some(None) };
            let changed = session.edit(cx, Args::FIRST, |tapes, by| tapes.change_entry(by, (shown.id, shown.version), edit), |_| None);
            changed.map(drop)
        }
        None => session.edit(cx, Args::FIRST, |tapes, by| tapes.put_entry(by, &to, entry), |_| None).map(drop),
    }
}

impl Commands {
    /// The open demos that came with their tour as scripts, which `session.reset_demo` resets (SCR-13).
    pub fn tour_demos(&self) -> Vec<SessionId> {
        let sessions = self.process.sessions();
        sessions.iter().filter(|session| tour_of(session).is_some()).map(|session| session.id).collect()
    }
}
