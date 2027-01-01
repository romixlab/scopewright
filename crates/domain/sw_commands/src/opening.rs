//! `session.new`, `open`, `attach` and `close`: the sessions of the process made, bound and ended (PLAT-8).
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

use crate::closing;
use crate::limits;
use crate::memory;
use crate::process::Process;
#[cfg(not(target_arch = "wasm32"))]
use crate::project;
use crate::project::{After, Project};
use crate::reaching;
#[cfg(not(target_arch = "wasm32"))]
use crate::references;
#[cfg(not(target_arch = "wasm32"))]
use crate::state::UNTITLED;
use crate::state::{Session, record_of};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::SessionId;
use sw_layout_commands::layouts;
use sw_session::Tapes;
use sw_session_api::{ChangeKind, SESSION_NAME_MAX, SESSIONS_MAX, SessionError};
use sw_session_clock::SessionClock;
use sw_session_host::calls::{connection, invalid, too_many};
use sw_session_host::lock::locked;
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
    let id = process.with_sessions(|sessions| sessions.reserve(max)).map_err(|_| too_many(max))?;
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
        .map_err(|_| too_many(max))?;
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

/// Refuses session `id` to a call of an agent or a script that is for another project.
pub(crate) fn own_alone(process: &Process, cx: &CallContext, id: SessionId) -> Reply<()> {
    if process.is_person(connection(cx)) || process.session(cx)?.id == id {
        return Ok(());
    }
    Err(invalid(
        0,
        "that is another project than this call is for: name it as `project`, or make it your default with session.attach",
    ))
}

/// Takes the caller of `cx` to session `id`: a person's window shows it, for an agent or a script it is the default from now
/// on.
pub(crate) fn attach(process: &Process, cx: &CallContext, id: SessionId) -> Reply<()> {
    let connection = connection(cx);
    let gone = if process.is_person(connection) {
        process.attach(connection, id)
    } else {
        process.open_project(id).and_then(|(to, _)| locked(&process.works).go(connection, to))
    };
    gone.ok_or_else(|| invalid(0, "no such session: session.list names the open ones"))
}

/// Shows the person of `cx` session `id`, which they made or opened; an agent or a script stays where it is.
pub(crate) fn enter(process: &Process, cx: &CallContext, id: SessionId) -> Reply<()> {
    if process.is_person(connection(cx)) {
        attach(process, cx, id)
    } else {
        Ok(())
    }
}

/// The session the person of `cx` is about to leave; `None` for an agent or a script, which stays.
pub(crate) fn leaving(process: &Process, cx: &CallContext) -> Option<Arc<Session>> {
    let connection = connection(cx);
    process.is_person(connection).then(|| process.window_session(connection))
}

/// Opens a new, untitled session named `name` and shows it to a person who calls; it takes the place of an empty one they
/// were on.
pub(crate) fn new(process: &Process, cx: &CallContext, name: MaxLen<String, SESSION_NAME_MAX>) -> Reply<SessionId> {
    if name.trim().is_empty() {
        return Err(invalid(0, "a session name is not blank"));
    }
    let left = leaving(process, cx);
    let session = make((process, cx), name, |record| untitled(process, record))?;
    session.set_maker(process.actors.arrival(connection(cx)));
    enter(process, cx, session.id)?;
    replace_empty(process, left, session.id);
    Ok(session.id)
}

/// The tapes of a new untitled session with `record`, in RAM: they spill to
/// disk when the process has folders.
pub(crate) fn untitled(process: &Process, record: [u8; 16]) -> Reply<Opened> {
    let limits = *locked(&process.limits);
    let wall_zero = process.common().clock.wall_zero();
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(folders) = locked(&process.folders).clone() {
        let (tapes, project) = project::untitled(&folders, (record, wall_zero), &limits).map_err(|e| project::io("made", &e))?;
        return Ok((tapes, Some(project)));
    }
    let captures = limits::store(&limits, record, SessionClock::new(record, wall_zero)).map_err(|e| Error::internal(e.to_string()))?;
    Ok((Tapes::new(captures, record), None))
}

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
        left_out = crate::session::decoders::opened(process, session, me.id);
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

/// Shows the person `words` of the decoders that the project of a session keeps and that are not attached, if any.
pub(crate) fn tell_left_out(process: &Process, of: (sw_api_types::ActorId, SessionId), words: Option<&str>) {
    if let Some(words) = words
        && let Err(error) = crate::notify::tell(process, of, words)
    {
        // the log has the words already
        crate::session::decoders::not_attached(&error);
    }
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

/// The project opened or made in session `id` takes the place of the empty session `left` the person was on, also when a
/// tab holds that one.
pub(crate) fn replace_empty(process: &Process, left: Option<Arc<Session>>, id: SessionId) {
    if let Some(left) = left.filter(|left| left.id != id && left.pristine()) {
        crate::tabs::end(process, left.id);
        process.close_if_unused(left.id);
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
    end(process, &CallContext::local(), session, true).await
}

/// Closes the caller's session, refused while it has unsaved changes unless `discard`: see the module. Its scripts end
/// first, while they are still bound to it, then what was allowed or asked for it; a refused close changes nothing.
pub(crate) async fn close(process: &Process, cx: &CallContext, discard: bool) -> Reply<()> {
    let path = if discard { reaching::DISCARDING } else { reaching::CLOSING };
    let session = reaching::checked(process, cx, path)?;
    end(process, cx, session, discard).await
}

/// Ends `session` as [close] does for the caller of `cx`.
async fn end(process: &Process, cx: &CallContext, session: Arc<Session>, discard: bool) -> Reply<()> {
    closing::may_close(&session, discard)?;
    let key = session.key();
    let _nothing_binds = session.closes();
    let _none_starts = sw_scripts::end_of(process, cx, &session).await?;
    if session.key() != key {
        // Another call closed it meanwhile: what the session holds now is not what this one was to close.
        return Ok(());
    }
    // Its scripts took their time: nothing has changed when it is refused now.
    closing::may_close(&session, discard)?;
    let left = sw_scripts::left_by(process, &session);
    let widgets = layouts::widgets_of(process, &session);
    process.end_project(&session);
    if process.with_sessions(|sessions| sessions.alone(session.id)) {
        closing::close(&session, discard, After::Untitled)?;
        layouts::close_widgets(process, &widgets);
        sw_scripts::closed(process, &session, left);
        crate::page_files::forget(process, &session);
        process.unshare(session.id);
        session.set_maker(None);
        session.is_demo.store(false, Ordering::Release);
        crate::demo_dongle::let_go(&session);
        process.note(ChangeKind::Sessions);
        return Ok(());
    }
    closing::close(&session, discard, After::Ended)?;
    layouts::close_widgets(process, &widgets);
    sw_scripts::closed(process, &session, left);
    crate::demo_dongle::let_go(&session);
    // A session closed by another caller meanwhile is gone already.
    drop(process.remove(session.id));
    Ok(())
}
