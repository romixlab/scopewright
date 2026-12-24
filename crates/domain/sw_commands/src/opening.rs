//! `session.new`, `open`, `attach` and `close`: the sessions of the process made, bound and ended (PLAT-8).
//!
//! A new session is untitled, its data in RAM ([crate::memory]): it spills to a scratch folder of its own when the
//! process has folders.
//! A project opens in a session of its own, or the session that has it open already is attached to; one opened
//! anew hands the layout it kept to the window that will show it, before the focus moves there. The caller's
//! connection binds to the session made or opened, and the person's moves the focus there; the session the caller
//! leaves closes when it holds nothing and nobody else is on it. An agent in a tile stays on its tile's project
//! (AI-27): what it makes or opens is there for the person, and an attach to another session is refused.
//! A close ends the caller's session and its connections move to the focused one; the only
//! session gets a new untitled project in its place instead.

use crate::calls::{connection, invalid};
use crate::lock::locked;
use crate::memory;
use crate::process::Process;
use crate::project::{self, After, Project};
use crate::reaching;
use crate::scripts;
#[cfg(not(target_arch = "wasm32"))]
use crate::session::UNTITLED;
use crate::state::{Session, record_of};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{LimitError, SessionId};
use sw_capture::{Captures, SessionClock};
use sw_session::Tapes;
use sw_session_api::{ChangeKind, SESSION_NAME_MAX, SESSIONS_MAX, SessionError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Entry;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The tapes of a new session with its record, and its project on disk if it has one.
type Opened = (Tapes, Option<Project>);

/// The part of the sessions open at once that agents and scripts leave to the person: one in this many, at least one.
const KEPT_FOR_PERSON: usize = 4;

/// Makes a session for the caller of `cx` named `name` whose tapes and project `open` gives for its record, and lists it.
pub(crate) fn make(
    (process, cx): (&Process, &CallContext),
    name: MaxLen<String, SESSION_NAME_MAX>,
    open: impl FnOnce([u8; 16]) -> Reply<Opened>,
) -> Reply<Arc<Session>> {
    let max = open_max(process, cx);
    let id = process.with_sessions(|sessions| sessions.reserve(max)).map_err(|_| full(max))?;
    let record = record_of(process.record, id);
    let (tapes, project) = open(record)?;
    let session = Arc::new(Session::new(process.common(), (id, name), tapes, record, project));
    memory::keep(&session);
    let layout = locked(&process.layout)
        .name()
        .map(|name| MaxLen::new(name.as_str().to_owned()).expect("a layout name fits"));
    session.view().set_layout(layout);
    #[cfg(not(target_arch = "wasm32"))]
    if session.read_only() {
        crate::read_only::follow(&session);
    }
    let used: Vec<Index<Entry, u8>> = process.sessions().iter().filter_map(|other| other.colour()).collect();
    session.ensure_colour(&used);
    process
        .with_sessions(|sessions| sessions.add(id, Arc::clone(&session), max))
        .map_err(|_| full(max))?;
    process.note(ChangeKind::Sessions);
    Ok(session)
}

/// Most sessions open at once with one more of the caller of `cx`: the setting `session.open_max`, under the contract's
/// own bound, [SESSIONS_MAX]. An agent or a script leaves the person room, see [KEPT_FOR_PERSON].
fn open_max(process: &Process, cx: &CallContext) -> usize {
    let max = locked(&process.tape_settings).open_max.get().min(SESSIONS_MAX);
    if process.is_person(connection(cx)) {
        max
    } else {
        max - max.div_ceil(KEPT_FOR_PERSON)
    }
}

/// The answer to one session more than `max`.
fn full(max: usize) -> CallError<SessionError> {
    let max = u32::try_from(max).unwrap_or(u32::MAX);
    CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } })
}

/// Refuses session `id` to an agent in a tile of another one.
pub(crate) fn own_alone(process: &Process, cx: &CallContext, id: SessionId) -> Reply<()> {
    match process.seated_in(connection(cx)) {
        Some(own) if own != id => Err(invalid(0, "an agent in a tile stays on its tile's project")),
        _ => Ok(()),
    }
}

/// Binds the caller of `cx` to session `id`; an agent in a tile only to its tile's.
pub(crate) fn attach(process: &Process, cx: &CallContext, id: SessionId) -> Reply<()> {
    own_alone(process, cx, id)?;
    process.attach(connection(cx), id).ok_or_else(|| invalid(0, "no such session"))
}

/// Binds the caller of `cx` to session `id`, which it made or opened; an agent in a tile stays where it is.
pub(crate) fn enter(process: &Process, cx: &CallContext, id: SessionId) -> Reply<()> {
    match process.seated_in(connection(cx)) {
        Some(_) => Ok(()),
        None => attach(process, cx, id),
    }
}

/// Opens a new, untitled session named `name` and binds the caller to it; it takes the place of an empty one the caller
/// was on.
pub(crate) fn new(process: &Process, cx: &CallContext, name: MaxLen<String, SESSION_NAME_MAX>) -> Reply<SessionId> {
    if name.trim().is_empty() {
        return Err(invalid(0, "a session name is not blank"));
    }
    let left = process.session(cx);
    let session = make((process, cx), name, |record| untitled(process, record, core::convert::identity))?;
    session.set_maker(process.actors.arrival(connection(cx)));
    enter(process, cx, session.id)?;
    replace_empty(process, cx, (&left, session.id));
    Ok(session.id)
}

/// The tapes of a new untitled session with `record`, in RAM, its store as `carrying` makes it carry bundles: they spill
/// to disk when the process has folders.
pub(crate) fn untitled(process: &Process, record: [u8; 16], carrying: fn(Captures) -> Captures) -> Reply<Opened> {
    let limits = *locked(&process.limits);
    let wall_zero = process.common().clock.wall_zero();
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(folders) = locked(&process.folders).clone() {
        let (tapes, project) =
            project::untitled(&folders, (record, wall_zero), (&limits, carrying)).map_err(|e| project::io("made", &e))?;
        return Ok((tapes, Some(project)));
    }
    let captures = memory::store(&limits, record, SessionClock::new(record, wall_zero)).map_err(|e| Error::internal(e.to_string()))?;
    Ok((Tapes::new(carrying(captures), record), None))
}

/// Opens the project at `path` in a session of its own, or finds the session that has it open, and binds the
/// caller to it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open(process: &Process, cx: &CallContext, path: &str) -> Reply<SessionId> {
    let folders = locked(&process.folders).clone().ok_or_else(|| Error::unavailable(project::NO_FILES))?;
    let file = project::file_for(&folders, &process.actors, (cx, sw_actors::Access::Read), path)?;
    let references_in = project::references_in(&folders, &process.actors, cx)?;
    let me = process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let left = process.session(cx);
    let (id, fresh) = session_for((process, cx), &folders, (&file, references_in.as_deref()))?;
    let session = process.with_sessions(|sessions| sessions.get(id).cloned());
    // Before the caller's focus moves: the first frame that shows the project has its results' jobs and its tiles.
    if let Some(session) = session.as_ref().filter(|_| fresh) {
        session.opening.store(true, Ordering::Release);
        crate::scripts::opened(process, session);
        sw_jobs::recipes::resume((session, me.id));
        crate::layouts::arrange_project(process, session);
    }
    enter(process, cx, id)?;
    replace_empty(process, cx, (&left, id));
    if let Some(session) = session {
        // Until here one laid out in its own window would leave the main one on the empty session.
        session.opening.store(false, Ordering::Release);
        crate::compare::opened(process, cx, &folders, &session)?;
    }
    Ok(id)
}

/// The session that has the project `file` open, or a new one that opens it, and whether it is new.
#[cfg(not(target_arch = "wasm32"))]
fn session_for(
    (process, cx): (&Process, &CallContext),
    folders: &sw_paths::Folders,
    (file, references_in): (&std::path::Path, Option<&std::path::Path>),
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

/// The project opened or made in session `id` takes the place of the empty session `left` the caller was on, also when
/// a tab holds that one; not while the caller stays on it, as an agent in a tile does.
pub(crate) fn replace_empty(process: &Process, cx: &CallContext, (left, id): (&Session, SessionId)) {
    if left.id != id && process.session(cx).id != left.id && left.pristine() {
        crate::tabs::end(process, left.id);
        process.close_if_unused(left.id);
    }
}

/// Opens the project `file` in a session of its own, and takes the file off the recoverable ones.
#[cfg(not(target_arch = "wasm32"))]
fn open_new(
    (process, cx): (&Process, &CallContext),
    folders: &sw_paths::Folders,
    (file, references_in): (&std::path::Path, Option<&std::path::Path>),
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

/// Closes the caller's session, refused while it has unsaved changes unless `discard`: see the module. Its scripts end
/// first, while they are still bound to it; a refused close stops none.
pub(crate) async fn close(process: &Process, cx: &CallContext, discard: bool) -> Reply<()> {
    let path = if discard { reaching::DISCARDING } else { reaching::CLOSING };
    let session = reaching::checked(process, cx, path)?;
    project::may_close(&session, discard)?;
    let _closing = scripts::end_of(process, cx, &session).await?;
    let left = scripts::left_by(process, &session);
    if process.with_sessions(|sessions| sessions.alone(session.id)) {
        project::close(&session, discard, After::Untitled)?;
        scripts::closed(process, &session, left);
        crate::page_files::forget(process, &session);
        // The session goes on with a new project, which is not the one its tiles' agents were started in.
        process.end_seats(session.id);
        session.set_maker(None);
        session.is_demo.store(false, Ordering::Release);
        crate::demo_dongle::let_go(&session);
        process.note(ChangeKind::Sessions);
        return Ok(());
    }
    project::close(&session, discard, After::Ended)?;
    scripts::closed(process, &session, left);
    crate::demo_dongle::let_go(&session);
    // A session closed by another caller meanwhile is gone already.
    drop(process.remove(session.id));
    Ok(())
}
