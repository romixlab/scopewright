//! Project files in a browser page (PLAT-6): a page has no folders. The person picks a file, whose bytes the page
//! keeps under its name, and a save goes back to them as a download.
//!
//! [Commands::use_page_files](crate::Commands::use_page_files) gives the page's side. From then on `session.open` and
//! `session.tapes.open_file` take a picked file by its name and `session.project.save_as` gives the file away. The session
//! stays in memory after a save: the page cannot write the same file again, so each save is another download.
//!
//! The results of the analyses are not in the download: their recipes are, and an open computes them again.

use crate::calls::{connection, invalid};
use crate::lock::locked;
use crate::process::Process;
use crate::project::{self, EXTENSION};
use crate::session::UNTITLED;
use crate::storing::{keep_layout, stored};
use crate::{calls, layouts, memory, opening, suggest};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_adc::tracks::carrying_channels;
use sw_api_types::SessionId;
use sw_capture::{CaptureError, Captures, SessionClock};
use sw_jobs::recipes::Recipes;
use sw_session::Tapes;
use sw_session_api::{ChangeKind, FileOpened, PROJECT_PATH_MAX, ProjectPathOwned, SESSION_NAME_MAX, SessionError};
use sw_settings::MemoryFull;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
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
}

/// The page's files, where the process runs in one.
pub(crate) fn of(process: &Process) -> Option<Arc<dyn PageFiles>> {
    locked(&process.page_files).clone()
}

/// Opens the project the person picked as `name` in a session of its own, and binds the caller to it.
pub(crate) fn open(process: &Process, cx: &CallContext, files: &dyn PageFiles, name: &str) -> Reply<SessionId> {
    let me = process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let bytes = files.take(name).ok_or(CallError::Api(SessionError::NotFound))?;
    let left = process.session(cx);
    let untitled = MaxLen::new(UNTITLED.to_owned()).expect("the name is short");
    let session = opening::make((process, cx), untitled, |record| Ok((tapes(process, &bytes, record)?, None)))?;
    drop(bytes);
    session.rename_to(stem(name));
    // As for a project on disk: the first frame that shows it has its results' jobs and its tiles.
    session.opening.store(true, Ordering::Release);
    sw_jobs::recipes::resume((&session, me.id));
    layouts::arrange_project(process, &session);
    opening::enter(process, cx, session.id)?;
    opening::replace_empty(process, cx, (&left, session.id));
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

/// Gives the person the caller's session as a project file named `name`, else by [suggest_path]: see the module. A
/// recording goes on, and the file holds it up to now.
pub(crate) async fn save(process: &Process, cx: &CallContext, files: &dyn PageFiles, name: Option<&str>) -> Reply<()> {
    process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let session = process.session(cx);
    let name = match name {
        Some(name) => named(name)?,
        None => suggest::file_name(process, &session),
    };
    let layout = layouts::project_layout(process, session.id).await;
    keep_layout(&session, layout.as_ref());
    let (now, recipes) = (session.clock.now(), Recipes::of(&*session));
    let captures = session.change_tapes(|tapes| {
        let captures = stored(tapes, now, &recipes)?;
        tapes.seal_recording().map_err(project::tape_error)?;
        Ok::<_, CallError<SessionError>>(captures)
    })?;
    let mut bytes = Vec::new();
    captures.write_bytes(&mut bytes).map_err(|e| project::io("written", &e))?;
    files.give(&name, bytes).map_err(Error::unavailable)?;
    session.rename_to(stem(&name));
    project::moved(&session);
    process.note(ChangeKind::Sessions);
    Ok(())
}

/// The file name a save of the caller's session gives its download.
pub(crate) fn suggest_path(process: &Process, cx: &CallContext) -> Reply<ProjectPathOwned> {
    let name = suggest::file_name(process, &process.session(cx));
    let name = MaxLen::<String, PROJECT_PATH_MAX>::new(name).map_err(|_too_long| Error::internal("the suggested name is too long"))?;
    Ok(ProjectPathOwned(name))
}

/// The tapes of the project in `bytes`, kept in memory, for a session with `record`.
fn tapes(process: &Process, bytes: &[u8], record: [u8; 16]) -> Reply<Tapes> {
    let limits = *locked(&process.limits);
    let clock = SessionClock::new(record, process.clock.wall_zero());
    let drops = limits.memory_full == MemoryFull::DropOldest;
    let captures = Captures::from_bytes(bytes, (limits.memory_max, drops), memory::app_session(record), clock);
    let captures = captures.map_err(|error| refused(&error, &limits))?;
    Tapes::stored(carrying_channels(captures), record).map_err(project::tape_error)
}

/// The answer to bytes that do not open as a project.
fn refused(error: &CaptureError, limits: &memory::Limits) -> CallError<SessionError> {
    if let Some(bytes) = error.above_memory() {
        return CallError::Api(SessionError::NoRoom { bytes, memory_max: limits.memory_max });
    }
    if error.misses_reference() {
        return Error::unavailable("the project refers to another project file, which a page cannot open").into();
    }
    project::open_error(error)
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
