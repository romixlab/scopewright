//! `session.new`, `open`, `attach` and `close`: the sessions of the process made ([crate::making]), bound
//! ([crate::attaching]) and ended (PLAT-8).
//!
//! A new session is untitled, its data in RAM ([crate::memory]): it spills to a scratch folder of its own when the
//! process has folders.
//! A project opens in a session of its own, or the session that has it open already is attached to; one opened
//! anew hands the layout it kept to the window that will show it, before the focus moves there. The person's
//! connection binds to the session made or opened, and moves the focus there; the session it leaves closes when it holds
//! nothing and nobody else is on it. The default project of an agent or a script stays as it is (AI-27): what it makes or
//! opens is there for the person, and a call goes there by naming it, or after `session.attach`.
//! A close ends the caller's session: the person's windows on it go to the focused one, an agent whose
//! default it was names a project in each call from then on ([crate::working]). The only session gets a new untitled project in its place instead.

#[cfg(not(target_arch = "wasm32"))]
use crate::attaching::enter;
#[cfg(not(target_arch = "wasm32"))]
use crate::attaching::leaving;
use crate::closing;
use crate::cutting::Saw;
use crate::finishing;
#[cfg(not(target_arch = "wasm32"))]
use crate::making::make;
#[cfg(not(target_arch = "wasm32"))]
use crate::making::replace_empty;
#[cfg(not(target_arch = "wasm32"))]
use crate::making::tell_left_out;
use crate::process::Process;
#[cfg(not(target_arch = "wasm32"))]
use crate::project;
use crate::project::After;
use crate::reaching;
#[cfg(not(target_arch = "wasm32"))]
use crate::references;
use crate::state::Session;
#[cfg(not(target_arch = "wasm32"))]
use crate::state::UNTITLED;
use std::sync::Arc;
use std::sync::atomic::Ordering;
#[cfg(not(target_arch = "wasm32"))]
use sw_api_types::SessionId;
use sw_layout_commands::layouts;
use sw_session_api::{ChangeKind, SessionError};
#[cfg(not(target_arch = "wasm32"))]
use sw_session_host::calls::connection;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::call::Error;
#[cfg(not(target_arch = "wasm32"))]
use ww_api::prelude::MaxLen;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Opens the project at `path` in a session of its own, or finds the session that has it open, and binds the
/// caller to it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open(process: &Process, cx: &CallContext, path: &str) -> Reply<SessionId> {
    let folders = locked(&process.folders).clone().ok_or_else(|| Error::unavailable(project::NO_FILES))?;
    let file = named(process, cx, &folders, path)?;
    let references_in = references::references_in(process, &folders, cx)?;
    let me = process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let left = leaving(process, cx);
    let found = session_for((process, cx), &folders, (&file, references_in.as_deref()));
    let (id, fresh) = found.inspect_err(|e| process.note_newer(me.kind, e))?;
    let session = process.with_sessions(|sessions| sessions.get(id).cloned());
    let mut left_out = None;
    // Before the caller's focus moves: the first frame that shows the project has its results' jobs and its tiles.
    if let Some(session) = session.as_ref().filter(|_| fresh) {
        session.opening.store(true, Ordering::Release);
        // the first: what follows is computed and shown by them
        sw_data_commands::settings::follow(process, &**session);
        sw_scripts::opened(process, session);
        left_out = crate::decoders::opened(process, session, me.id);
        sw_jobs::recipes::resume((session, me.id));
        sw_layout_commands::layouts::arrange_project(process, session);
    }
    enter(process, cx, id)?;
    replace_empty(process, left, id);
    tell_left_out(process, (me.id, id), left_out.as_deref());
    note_opened((process, cx), &folders, &file);
    if let Some(session) = session {
        // Until here one laid out in its own window would leave the main one on the empty session.
        session.opening.store(false, Ordering::Release);
        crate::compare::opened(process, cx, &folders, &session)?;
    }
    Ok(id)
}

/// Has `session.recent` list the project `file` that the person of `cx` opened; what an agent or a script opens is not theirs.
#[cfg(not(target_arch = "wasm32"))]
fn note_opened((process, cx): (&Process, &CallContext), folders: &sw_paths::Folders, file: &std::path::Path) {
    if process.is_person(connection(cx))
        && let Err(error) = crate::opened_elsewhere::note(folders, file)
    {
        crate::marks::project_failed("noted as opened", &error);
    }
}

/// The project file that `path` names for the caller of `cx`, who may read it.
#[cfg(not(target_arch = "wasm32"))]
fn named(process: &Process, cx: &CallContext, folders: &sw_paths::Folders, path: &str) -> Reply<std::path::PathBuf> {
    let file = project::file_for(folders, &process.actors, (cx, sw_actors::Access::Read), path)?;
    crate::far_reads::given(process, cx, path, file).ok_or(CallError::Api(SessionError::PathRefused))
}

/// The session that has the project `file` open, or a new one that opens it, and whether it is new.
#[cfg(not(target_arch = "wasm32"))]
fn session_for(
    (process, cx): (&Process, &CallContext),
    folders: &sw_paths::Folders,
    (file, references_in): (&std::path::Path, Option<&[std::path::PathBuf]>),
) -> Reply<(SessionId, bool)> {
    let holder = process
        .sessions()
        .into_iter()
        .find(|session| locked(&session.project).as_ref().is_some_and(|project| project.holds(file)));
    match holder {
        Some(session) => Ok((session.id, false)),
        None => Ok((open_new((process, cx), folders, (file, references_in))?, true)),
    }
}

/// Opens the project `file` in a session of its own, and takes the file off the recoverable ones.
#[cfg(not(target_arch = "wasm32"))]
fn open_new(
    (process, cx): (&Process, &CallContext),
    folders: &sw_paths::Folders,
    (file, references_in): (&std::path::Path, Option<&[std::path::PathBuf]>),
) -> Reply<SessionId> {
    let name = MaxLen::new(UNTITLED.to_owned()).expect("the name is short");
    let id = make((process, cx), name, |record| {
        project::opened(folders, (record, process.common().clock.wall_zero()), (file.to_owned(), references_in))
            .map(|(tapes, project)| (tapes, Some(project)))
    })?
    .id;
    drop(process.take_recoverable(file));
    Ok(id)
}

/// Opens the project of another PC that `shown` reads in a session of its own, and shows it to the person of `cx` (SHR-2).
/// Nothing that the project keeps starts here: no script, recipe, setting or layout of it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open_shared(process: &Process, cx: &CallContext, shown: crate::ports::share::Shown) -> Reply<SessionId> {
    let folders = locked(&process.folders).clone().ok_or_else(|| Error::unavailable(project::NO_FILES))?;
    let left = leaving(process, cx);
    let name = MaxLen::new(UNTITLED.to_owned()).expect("the name is short");
    let session = make((process, cx), name, |record| {
        project::shared(&folders, (record, process.common().clock.wall_zero()), shown).map(|(tapes, project)| (tapes, Some(project)))
    })?;
    enter(process, cx, session.id)?;
    replace_empty(process, left, session.id);
    Ok(session.id)
}

/// Ends session `id`, which shows the project of another PC and holds nothing of this one.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn end_shared(process: &Process, id: SessionId) -> Reply<()> {
    let Some(session) = process.with_sessions(|sessions| sessions.get(id).cloned()) else {
        return Ok(());
    };
    end(process, &CallContext::local(), (session, Saw::ANY), true).await
}

/// Closes the caller's session, refused while it has unsaved changes unless `discard`: see the module. Its scripts end
/// first, while they are still bound to it, then what was allowed or asked for it; a refused close changes nothing, but one a full
/// disk refuses ended the scripts and the recording (REC-27). Refused too where a recording began since the gate judged the call.
pub(crate) async fn close(process: &Process, cx: &CallContext, discard: bool) -> Reply<()> {
    let path = if discard { reaching::DISCARDING } else { reaching::CLOSING };
    let checked = reaching::checked(process, cx, path)?;
    end(process, cx, checked, discard).await
}

/// Ends `session` as [close] does for the caller of `cx`, with the recording that it `saw`.
async fn end(process: &Process, cx: &CallContext, (session, saw): (Arc<Session>, Saw), discard: bool) -> Reply<()> {
    closing::may_close(&session, discard)?;
    saw.lets(sw_recording::record::running(&*session))?;
    let key = session.key();
    let _nothing_binds = session.closes();
    let _none_starts = sw_scripts::end_of(process, cx, &session).await?;
    if session.key() != key {
        // Another call closed it meanwhile: what the session holds now is not what this one was to close.
        return Ok(());
    }
    // Its scripts took their time: nothing has changed when it is refused now.
    closing::may_close(&session, discard)?;
    // what a keep rule holds in RAM: the disk may refuse it, and the session stays then
    finishing::settle(&session, &saw, discard).await?;
    closing::may_close(&session, discard)?;
    let left = sw_scripts::left_by(process, &session);
    let widgets = layouts::widgets_of(process, &session);
    process.end_project_if(&session, |tapes| saw.lets(tapes.recording().map(|(at, _)| at)))?;
    let is_alone = close_store(process, &session, discard)?;
    layouts::close_widgets(process, &widgets);
    sw_scripts::closed(process, &session, left);
    leave(process, &session, is_alone);
    Ok(())
}

/// Closes what `session` holds; whether it is the only one, which goes on without a name.
fn close_store(process: &Process, session: &Arc<Session>, discard: bool) -> Reply<bool> {
    let is_alone = process.with_sessions(|sessions| sessions.alone(session.id));
    closing::close(session, discard, if is_alone { After::Untitled } else { After::Ended })?;
    Ok(is_alone)
}

/// Leaves the closed `session`: the only one goes on without a name, any other is gone.
fn leave(process: &Process, session: &Arc<Session>, is_alone: bool) {
    if is_alone {
        return begin_anew(process, session);
    }
    sw_demo_commands::let_go(&**session);
    // A session closed by another caller meanwhile is gone already.
    drop(process.remove(session.id));
}

/// Has the only session, whose project closed, be a new one without a name: nothing of the one before stays with it.
fn begin_anew(process: &Process, session: &Arc<Session>) {
    crate::page_files::forget(process, session);
    process.unshare(session.id);
    session.set_maker(None);
    session.is_demo.store(false, Ordering::Release);
    sw_demo_commands::let_go(&**session);
    process.note(ChangeKind::Sessions);
}
