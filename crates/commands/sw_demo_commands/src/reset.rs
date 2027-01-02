//! `session.reset_demo`: the shipped scripts of the demo brought back into it (SCR-13).
//!
//! Each step is an edit of the caller, so undo takes it back. Tracks, comments and scripts of the person's own stay.

use crate::host::{DemoHost, DemoSession, Reply};
use crate::open::{tour_entries, tour_scripts};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{SessionTime, TargetOwned, TimeRange};
use sw_items::script_entry::ScriptEntryOwned;
use sw_jobs::Host as _;
use sw_recording::RecordHost;
use sw_session::EntryEdit;
use sw_session_api::ChangeKind;
use sw_session_host::calls::{connection, wrong_state};
use wire_weaver::CallContext;
use wire_weaver::call::Error;

/// Why a session has nothing to reset; an answer about the state holds 64 bytes of text.
const NO_TOUR: &str = "no demo of scripts is open here: start.script_tour opens one";

/// Brings the shipped scripts and their places back into the demo the caller of `cx` is on.
///
/// # Errors
///
/// When it is on no demo with a tour, and when the project does not take the scripts.
pub async fn reset<H: DemoHost>(process: &Arc<H>, cx: &CallContext) -> Reply<()> {
    let session = RecordHost::session_of(&**process, cx)?;
    let me = RecordHost::actors(&**process)
        .me(connection(cx))
        .map_err(|error| Error::denied(error.to_string()))?;
    let from = tour_of(&*session).ok_or_else(|| wrong_state(NO_TOUR))?;
    // the scripts first: an entry of the timeline names one
    put_scripts(&*session, cx)?;
    for (range, entry) in tour_entries(from) {
        put_entry(&*session, cx, (range, &entry))?;
    }
    session.note(ChangeKind::Data);
    sw_scripts::project_changed(&**process, &session, me.id).await;
    Ok(())
}

/// Where the tour of the demo in `session` begins; `None` for another project, and for a demo without one.
pub fn tour_of(session: &impl DemoSession) -> Option<SessionTime> {
    session.tour_from().get().copied().filter(|_| session.is_demo().load(Ordering::Acquire))
}

/// Puts the shipped scripts back that are not as they came.
fn put_scripts(session: &impl DemoSession, cx: &CallContext) -> Reply<()> {
    let scripts = tour_scripts();
    if session.tapes().has_scripts(&scripts) {
        return Ok(());
    }
    session.edit(cx, |tapes, by| tapes.restore_scripts(by, &scripts))
}

/// Puts `entry` back over `range` when the timeline has no such entry: the one of its script there is, else a new one.
fn put_entry(session: &impl DemoSession, cx: &CallContext, (range, entry): (TimeRange, &ScriptEntryOwned)) -> Reply<()> {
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
            session.edit(cx, |tapes, by| tapes.change_entry(by, (shown.id, shown.version), edit))
        }
        None => session.edit(cx, |tapes, by| tapes.put_entry(by, &to, entry).map(|placed| placed.entry)),
    }
}
