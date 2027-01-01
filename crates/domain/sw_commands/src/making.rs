//! Sessions made, untitled or for a project that opens, and the empty one they take the place of (PLAT-8).

use crate::attaching::enter;
use crate::attaching::leaving;
use crate::limits;
use crate::memory;
use crate::process::Process;
#[cfg(not(target_arch = "wasm32"))]
use crate::project;
use crate::project::Project;
use crate::state::{Session, record_of};
use std::sync::Arc;
use sw_api_types::SessionId;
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

/// The part of the sessions open at once that agents and scripts leave to the person: one in this many, at least one.
const KEPT_FOR_PERSON: usize = 4;

/// The tapes of a new session with its record, and its project on disk if it has one.
type Opened = (Tapes, Option<Project>);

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

/// The project opened or made in session `id` takes the place of the empty session `left` the person was on, also when a
/// tab holds that one.
pub(crate) fn replace_empty(process: &Process, left: Option<Arc<Session>>, id: SessionId) {
    if let Some(left) = left.filter(|left| left.id != id && left.pristine()) {
        crate::tabs::end(process, left.id);
        process.close_if_unused(left.id);
    }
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
