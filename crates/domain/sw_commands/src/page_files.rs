//! Project files in a browser page (PLAT-6): a page has no folders. The person picks a file, whose bytes the page
//! keeps under its name, and a save goes back to that file where the browser lets the page write it, else to a download.
//!
//! [Commands::use_page_files](crate::Commands::use_page_files) gives the page's side. From then on `session.open` and
//! `session.tapes.open_file` take a picked file by its name and `session.project.save_as` gives the file away. The session
//! stays in memory after a save.
//!
//! The file behind a session is the page's: it holds what the browser gave it to write with, and the session only the
//! file's name. A second open of the file finds that session. A person's save under the name they just chose in the browser's dialog writes that file, and so does each
//! `session.project.save` from then on. Every other save is a download. An agent's `save_as` is always one, as it would
//! have the browser ask the person; next to a file the page writes it is a copy, and the session keeps its unsaved state.
//!
//! The results of the analyses are not in the file: their recipes are, and an open computes them again.

use crate::limits;
use crate::process::Process;
use crate::project::{self, EXTENSION};
use crate::session::UNTITLED;
use crate::state;
use crate::state::Session;
use crate::storing::{keep_layout, stored};
use crate::{opening, suggest};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::SessionId;
use sw_capture::{CaptureError, Captures};
use sw_jobs::recipes::Recipes;
use sw_layout_commands::layouts;
use sw_layouts::Layout;
use sw_session::Tapes;
use sw_session_api::{ChangeKind, FileOpened, PROJECT_PATH_MAX, ProjectPathOwned, SESSION_NAME_MAX, SessionError};
use sw_session_clock::SessionClock;
use sw_session_host::calls;
use sw_session_host::calls::{connection, invalid, wrong_state};
use sw_session_host::lock::locked;
use sw_settings::MemoryFull;
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_api::prelude::MaxLen;

/// What a command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The files a person gave a page, and those the page gives back.
pub trait PageFiles: Send + Sync {
    /// The bytes of the file the person picked under `name`, which the page then lets go of; `None` for a name they
    /// did not pick.
    fn take(&self, name: &str) -> Option<Arc<[u8]>>;

    /// Gives the person `bytes` as the file `name`, a download.
    ///
    /// # Errors
    ///
    /// Why the page refused, in words.
    fn give(&self, name: &str, bytes: Vec<u8>) -> Result<(), String>;

    /// Whether the page can write to `file`.
    fn writes(&self, file: PageFile<'_>) -> bool;

    /// Asks the browser whether the page may write to `file` now. With `ask` the browser may put the question to the
    /// person, else it is refused what it was not allowed before.
    ///
    /// # Errors
    ///
    /// Why it may not, in words.
    fn allow(&self, file: PageFile<'_>, ask: bool) -> BoxFuture<'static, Result<(), String>>;

    /// Writes `bytes` as all of `file`, which keeps what it held when that fails.
    ///
    /// # Errors
    ///
    /// Why it is not written, in words.
    fn write(&self, file: PageFile<'_>, bytes: Vec<u8>) -> BoxFuture<'static, Result<(), String>>;

    /// The session that has the file chosen as `name` already: the same file, not one of the same name elsewhere.
    fn holder(&self, name: &str) -> Option<SessionId>;

    /// Keeps the file chosen as `name` as the one of `session`, in place of the one it had.
    fn keep(&self, session: SessionId, name: &str);

    /// Lets go of the file of `session`, if it has one.
    fn forget(&self, session: SessionId);
}

/// A file a page may write to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageFile<'a> {
    /// The one the person chose last, by this name: in the save dialog, or the one [PageFiles::take] gave.
    Chosen(&'a str),
    /// The one kept for a session.
    Kept(SessionId),
}

/// Where a save goes.
enum Target {
    /// The file kept for the session.
    Kept,
    /// The file the person just chose, by its name.
    Chosen(MaxLen<String, PROJECT_PATH_MAX>),
    /// A download of this name.
    Download(String),
}

impl Target {
    /// The file of the page it is in `session`; `None` for a download.
    fn file(&self, session: SessionId) -> Option<PageFile<'_>> {
        match self {
            Self::Kept => Some(PageFile::Kept(session)),
            Self::Chosen(name) => Some(PageFile::Chosen(name)),
            Self::Download(_) => None,
        }
    }

    /// The name of its download; empty for a file the page writes.
    fn name(&self) -> &str {
        match self {
            Self::Download(name) => name,
            Self::Kept | Self::Chosen(_) => "",
        }
    }
}

/// A save that runs, until it is dropped.
struct Saving<'a>(&'a Session);

impl<'a> Saving<'a> {
    /// Claims the save of `session`, refused while another one runs.
    fn claim(session: &'a Session) -> Reply<Self> {
        if session.page_saving.swap(true, Ordering::AcqRel) {
            return Err(busy());
        }
        Ok(Self(session))
    }
}

impl Drop for Saving<'_> {
    fn drop(&mut self) {
        self.0.page_saving.store(false, Ordering::Release);
    }
}

/// The refusal of a save or a close while a save runs.
pub(crate) fn busy() -> CallError<SessionError> {
    wrong_state("a save runs: wait for it to end")
}

/// Lets go of the file `session` was written to: its project is closed.
pub(crate) fn forget(process: &Process, session: &Session) {
    if locked(&session.page_file).take().is_some()
        && let Some(files) = of(process)
    {
        files.forget(session.id);
    }
}

/// The page's files, where the process runs in one.
pub(crate) fn of(process: &Process) -> Option<Arc<dyn PageFiles>> {
    locked(&process.page_files).clone()
}

/// Opens the project the person picked as `name` in a session of its own, or finds the session that has the file, and
/// binds the caller to it.
pub(crate) fn open(process: &Process, cx: &CallContext, files: &dyn PageFiles, name: &str) -> Reply<SessionId> {
    let me = process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let bytes = files.take(name).ok_or(CallError::Api(SessionError::NotFound))?;
    let left = opening::leaving(process, cx);
    if let Some(id) = files.holder(name) {
        opening::enter(process, cx, id)?;
        opening::replace_empty(process, left, id);
        return Ok(id);
    }
    let untitled = MaxLen::new(UNTITLED.to_owned()).expect("the name is short");
    let session = opening::make((process, cx), untitled, |record| Ok((tapes(process, &bytes, record)?, None)))?;
    drop(bytes);
    session.rename_to(stem(name));
    if files.writes(PageFile::Chosen(name)) {
        keep(files, &session, whole(name)?);
    }
    // As for a project on disk: the first frame that shows it has its results' jobs and its tiles.
    session.opening.store(true, Ordering::Release);
    let left_out = crate::session::decoders::opened(process, &session, me.id);
    sw_jobs::recipes::resume((&session, me.id));
    layouts::arrange_project(process, &session);
    opening::enter(process, cx, session.id)?;
    opening::replace_empty(process, left, session.id);
    opening::tell_left_out(process, (me.id, session.id), left_out.as_deref());
    session.opening.store(false, Ordering::Release);
    process.note(ChangeKind::Sessions);
    Ok(session.id)
}

/// Opens the file the person picked as `name`: a project; a page imports no sound.
pub(crate) fn open_file(process: &Process, cx: &CallContext, files: &dyn PageFiles, name: &str) -> Reply<FileOpened> {
    let extension = Path::new(name).extension().and_then(|extension| extension.to_str());
    if !extension.is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION)) {
        return Err(CallError::Api(SessionError::NotOpenable));
    }
    open(process, cx, files, name).map(FileOpened::Project)
}

/// Saves the caller's session as `name`, or where it was saved last: see the module. A recording goes on, and the file
/// holds it up to now.
pub(crate) async fn save(process: &Process, cx: &CallContext, files: &dyn PageFiles, name: Option<&str>) -> Reply<()> {
    process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let session = process.session(cx)?;
    let _saving = Saving::claim(&session)?;
    let person = process.is_person(connection(cx));
    let target = target(process, &session, files, (name, person))?;
    let file = target.file(session.id);
    if let Some(file) = file {
        // First of all: the browser asks the person only shortly after their click.
        files.allow(file, person).await.map_err(Error::unavailable)?;
    }
    let layout = layouts::project_layout(process, session.id).await;
    let bytes = sealed(&session, layout.as_ref())?;
    let written = match file {
        Some(file) => files.write(file, bytes).await,
        None => files.give(target.name(), bytes),
    };
    written.map_err(Error::unavailable)?;
    done(files, &session, target);
    state::moved(&session);
    process.note(ChangeKind::Sessions);
    Ok(())
}

/// Where a save of `session` as `name` goes, asked for by a `person` or not.
fn target(process: &Process, session: &Session, files: &dyn PageFiles, (name, person): (Option<&str>, bool)) -> Reply<Target> {
    Ok(match name {
        None if files.writes(PageFile::Kept(session.id)) => Target::Kept,
        None => Target::Download(suggest::file_name(process, session)),
        Some(name) if person && files.writes(PageFile::Chosen(name)) => {
            if files.holder(name).is_some_and(|holder| holder != session.id) {
                return Err(wrong_state("another session has this file open: close it first, or choose another file"));
            }
            Target::Chosen(whole(name)?)
        }
        Some(name) => Target::Download(named(name)?),
    })
}

/// The bytes of the project file of `session` with `layout`. Its tapes count as stored, and the session as unsaved until
/// [done], if it was.
fn sealed(session: &Session, layout: Option<&Layout>) -> Reply<Vec<u8>> {
    keep_layout(session, layout);
    let (now, recipes) = (session.clock.now(), Recipes::of(session));
    let captures = session.change_tapes(|tapes| {
        let unsaved = tapes.unstored();
        tapes.hold_unsaved(unsaved);
        let captures = stored(tapes, now, &recipes)?;
        tapes.seal_recording().map_err(project::tape_error)?;
        Ok::<_, CallError<SessionError>>(captures)
    })?;
    let mut bytes = Vec::new();
    captures.write_bytes(&mut bytes).map_err(|e| project::io("written", &e))?;
    Ok(bytes)
}

/// Settles `session` once `target` has its bytes: it is saved, except by a copy next to the file it is written to.
fn done(files: &dyn PageFiles, session: &Session, target: Target) {
    match target {
        Target::Kept => {}
        Target::Chosen(name) => {
            session.rename_to(stem(&name));
            keep(files, session, name);
        }
        Target::Download(_) if locked(&session.page_file).is_some() => return,
        Target::Download(name) => session.rename_to(stem(&name)),
    }
    session.tapes().hold_unsaved(false);
}

/// Makes the file chosen as `name` the one `session` is written to.
fn keep(files: &dyn PageFiles, session: &Session, name: MaxLen<String, PROJECT_PATH_MAX>) {
    files.keep(session.id, &name);
    *locked(&session.page_file) = Some(name);
}

/// `name` as a session keeps it.
fn whole(name: &str) -> Reply<MaxLen<String, PROJECT_PATH_MAX>> {
    MaxLen::new(name.to_owned()).map_err(|_too_long| invalid(0, "the file's name is too long"))
}

/// The file name a save of the caller's session gives its download.
pub(crate) fn suggest_path(process: &Process, cx: &CallContext) -> Reply<ProjectPathOwned> {
    let name = suggest::file_name(process, &*process.session(cx)?);
    let name = MaxLen::<String, PROJECT_PATH_MAX>::new(name).map_err(|_too_long| Error::internal("the suggested name is too long"))?;
    Ok(ProjectPathOwned(name))
}

/// The tapes of the project in `bytes`, kept in memory, for a session with `record`.
fn tapes(process: &Process, bytes: &[u8], record: [u8; 16]) -> Reply<Tapes> {
    let limits = *locked(&process.limits);
    let clock = SessionClock::new(record, process.clock.wall_zero());
    let drops = limits.memory_full == MemoryFull::DropOldest;
    let captures = Captures::from_bytes(bytes, (limits.memory_max, drops), limits::app_session(record), clock);
    let captures = captures.map_err(|error| refused(&error, &limits))?;
    let tapes = Tapes::stored(limits::carrying(captures), record).map_err(project::tape_error)?;
    // what a crash in the middle of an import left
    tapes.take_back_left_over();
    Ok(tapes)
}

/// The answer to bytes that do not open as a project.
fn refused(error: &CaptureError, limits: &limits::Limits) -> CallError<SessionError> {
    if let Some(bytes) = error.above_memory() {
        return CallError::Api(SessionError::NoRoom { bytes, memory_max: limits.memory_max });
    }
    if error.misses_reference() {
        return Error::unavailable("the project refers to another project file, which a page cannot open").into();
    }
    crate::open_refused::open_error(error)
}

/// The file name of `path`, with the extension of a project.
fn named(path: &str) -> Reply<String> {
    let name = Path::new(path).file_name().and_then(|name| name.to_str());
    let name = name.ok_or_else(|| invalid(0, "a project's file needs a name"))?;
    let has_extension = Path::new(name).extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION));
    Ok(if has_extension {
        name.to_owned()
    } else {
        format!("{name}.{EXTENSION}")
    })
}

/// The session's name for the file `name`: without its extension, cut to fit.
fn stem(name: &str) -> MaxLen<String, SESSION_NAME_MAX> {
    let stem = Path::new(name).file_stem().and_then(|stem| stem.to_str()).unwrap_or(UNTITLED);
    MaxLen::new(calls::cut(stem, SESSION_NAME_MAX).to_owned()).expect("cut to SESSION_NAME_MAX")
}
