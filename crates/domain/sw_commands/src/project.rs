//! A session's project (PLAT-8): the file its store writes, and opening, saving and closing it.
//!
//! A session on files writes its store to a project file from the start: an untitled one to a scratch folder of its
//! own under the untitled folder, which no agent reaches by a path; a named one to its file. A project opens in a
//! session of its own ([crate::opening]). A save stores the tapes
//! as items of the project and seals it; a save under a new name copies the project there and goes on in the copy,
//! the scratch folder removed. Both close the tapes' runs, so they are refused while a recording runs, and the next
//! act opens a new bench tape.
//!
//! A person's path is used as given; an agent's or a tool's lies inside the projects folder (AI-9), resolved by
//! [sw_actors::confine]. A path without an extension gets [EXTENSION]. A session in memory, as on the web, has no
//! file: open and save are unavailable there, and a close of the only session starts a new one in memory.
#![cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the browser keeps no project files (PLAT-6)"))]

use crate::calls::{cut, invalid, wrong_state};
use crate::lock::locked;
use crate::marks;
use crate::state::Session;
use std::path::{Path, PathBuf};
use sw_actors::Actors;
use sw_api_types::LimitError;
use sw_capture::{CaptureError, Captures, SessionClock, Tick};
use sw_paths::Folders;
use sw_session::{TapeError, Tapes};
use sw_session_api::{ChangeKind, PROJECT_PATH_MAX, SESSION_NAME_MAX, SessionError};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The extension of a project file, put on a path that has none.
pub const EXTENSION: &str = "wwt";
/// The name of an untitled project's file inside its scratch folder.
const UNTITLED_FILE: &str = "untitled.wwt";

/// Why a project file cannot be opened or saved in the browser.
pub(crate) const NO_FILES: &str = "the session keeps no project file";

/// What a project command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Why a session on files could not start.
#[derive(Debug)]
pub enum ProjectError {
    /// The scratch folder of the untitled project could not be made.
    Folder(std::io::Error),
    /// The untitled project's store could not be opened.
    Store(CaptureError),
}

impl core::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Folder(_) => f.write_str("the folder of the untitled project could not be made"),
            Self::Store(_) => f.write_str("the untitled project could not be opened"),
        }
    }
}

impl core::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Folder(e) => Some(e),
            Self::Store(e) => Some(e),
        }
    }
}

/// Where the session's project lies on disk.
pub(crate) struct Project {
    folders: Folders,
    /// The session of the app's calls in each project it writes: the record's first bytes.
    session: u64,
    /// The record of the session, which names its scratch folders.
    record: [u8; 16],
    /// The session's clock, on which its projects place their runs.
    clock: SessionClock,
    /// The file it was opened from or last saved to; none while it is untitled.
    saved: Option<Saved>,
    /// The scratch folder of the untitled project, until it is saved elsewhere or closed.
    scratch: Option<PathBuf>,
    /// Untitled projects made by the process, each in a scratch folder of its own.
    made: u32,
}

/// A project file the session opened or saved.
#[derive(Clone)]
pub(crate) struct Saved {
    file: PathBuf,
    /// The file's path as the session list shows it.
    pub(crate) path: MaxLen<String, PROJECT_PATH_MAX>,
    /// The file's name without its extension, cut to fit.
    pub(crate) name: MaxLen<String, SESSION_NAME_MAX>,
}

impl Saved {
    /// `file`, or an invalid argument when its path does not fit a project path.
    fn new(file: PathBuf) -> Reply<Self> {
        let path = file.to_str().and_then(|path| MaxLen::new(path.to_owned()).ok());
        let path = path.ok_or_else(|| invalid(0, "the project's path is too long or not text"))?;
        let stem = file.file_stem().map_or_else(Default::default, |stem| stem.to_string_lossy().into_owned());
        // A long file name shows its start; the path holds all of it.
        let name = MaxLen::new(cut(&stem, SESSION_NAME_MAX).to_owned()).expect("cut to SESSION_NAME_MAX");
        Ok(Self { file, path, name })
    }
}

impl Project {
    /// The project of a session in `folders`, of the session with `record` whose time 0 is `wall_zero` in UTC;
    /// untitled until [Self::untitled].
    pub(crate) fn new(folders: Folders, record: [u8; 16], wall_zero: Tick) -> Self {
        let mut first = [0; 8];
        first.copy_from_slice(&record[..8]);
        let session = u64::from_le_bytes(first);
        let clock = SessionClock::new(record, wall_zero);
        Self {
            folders,
            session,
            record,
            clock,
            saved: None,
            scratch: None,
            made: 0,
        }
    }

    /// The file the project was opened from or last saved to.
    pub(crate) fn saved(&self) -> Option<&Saved> {
        self.saved.as_ref()
    }

    /// Whether the project was opened from or last saved to `file`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn holds(&self, file: &Path) -> bool {
        self.saved.as_ref().is_some_and(|saved| same_file(&saved.file, file))
    }

    /// Makes a new untitled project in a scratch folder of its own; the one before stays until [Self::settle].
    ///
    /// # Errors
    ///
    /// [ProjectError] when the folder cannot be made or the store cannot be opened in it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn untitled(&mut self) -> Result<(Captures, PathBuf), ProjectError> {
        let hex: String = self.record.iter().map(|byte| format!("{byte:02x}")).collect();
        let folder = self.folders.untitled().join(format!("{hex}-{}", self.made));
        self.made += 1;
        std::fs::create_dir_all(&folder).map_err(ProjectError::Folder)?;
        let captures = Captures::open(&folder.join(UNTITLED_FILE), self.session, self.clock).map_err(ProjectError::Store)?;
        Ok((captures, folder))
    }

    /// The session goes on in `saved`, or untitled in `scratch`: the scratch folder before is removed.
    pub(crate) fn settle(&mut self, saved: Option<Saved>, scratch: Option<PathBuf>) {
        self.drop_scratch();
        self.saved = saved;
        self.scratch = scratch;
    }

    /// Removes the scratch folder of the untitled project; a folder that stays is logged.
    pub(crate) fn drop_scratch(&mut self) {
        if let Some(folder) = self.scratch.take() {
            Self::remove(&folder);
        }
    }

    /// Whether the project is untitled.
    pub(crate) fn untitled_now(&self) -> bool {
        self.saved.is_none()
    }

    /// Removes the scratch `folder`; a folder that stays is logged.
    fn remove(folder: &Path) {
        if let Err(error) = std::fs::remove_dir_all(folder) {
            marks::scratch_kept(&error);
        }
    }
}

/// The file `path` names for the caller of `cx`, a project file in `folders`: see the module.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn file_for(folders: &Folders, actors: &Actors, cx: &wire_weaver::CallContext, path: &str) -> Reply<PathBuf> {
    let me = actors.me(crate::calls::connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let mut named = PathBuf::from(path);
    if named.extension().is_none() {
        named.set_extension(EXTENSION);
    }
    let named = named.to_str().expect("a path made of text and the extension is text");
    let folder = folders.projects();
    std::fs::create_dir_all(&folder).map_err(|e| io("made", &e))?;
    sw_actors::confine(me.kind, &folder, named).map_err(|refused| {
        marks::path_refused(&refused);
        CallError::Api(SessionError::PathRefused)
    })
}

/// The untitled project of a new session with `record`, in a scratch folder of its own under `folders`.
///
/// # Errors
///
/// [ProjectError] when the folder cannot be made or the store cannot be opened in it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn untitled(folders: &Folders, record: [u8; 16], wall_zero: Tick) -> Result<(Tapes, Project), ProjectError> {
    let mut project = Project::new(folders.clone(), record, wall_zero);
    let (captures, scratch) = project.untitled()?;
    project.settle(None, Some(scratch));
    Ok((Tapes::new(captures, record), project))
}

/// The project at `file` for a new session with `record` whose time 0 is `wall_zero` in UTC, its tapes as stored
/// there.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn opened(folders: &Folders, (record, wall_zero): ([u8; 16], Tick), file: PathBuf) -> Reply<(Tapes, Project)> {
    if !file.try_exists().map_err(|e| io("read", &e))? {
        return Err(CallError::Api(SessionError::NotFound));
    }
    let saved = Saved::new(file)?;
    let mut project = Project::new(folders.clone(), record, wall_zero);
    let captures = Captures::open(&saved.file, project.session, project.clock).map_err(|e| open_error(&e))?;
    let tapes = Tapes::stored(captures, record).map_err(tape_error)?;
    project.settle(Some(saved), None);
    Ok((tapes, project))
}

/// The session's project, or why it has none.
fn project(session: &Session) -> Reply<std::sync::MutexGuard<'_, Option<Project>>> {
    let project = locked(&session.project);
    if project.is_none() {
        return Err(Error::unavailable(NO_FILES).into());
    }
    Ok(project)
}

/// Saves the project to its file: the tapes' runs closed and stored, the file sealed.
pub(crate) fn save(session: &Session) -> Reply<()> {
    let held = project(session)?;
    if held.as_ref().expect("checked by project()").saved().is_none() {
        return Err(wrong_state("an untitled project is saved with session.save_as"));
    }
    {
        let mut tapes = session.tapes();
        tapes.close_runs(session.clock.now()).map_err(tape_error)?;
        tapes.store().map_err(tape_error)?;
        tapes.captures().seal().map_err(|e| io("sealed", &e))?;
    }
    moved(session);
    Ok(())
}

/// Saves the project to a new file at `path` and goes on in it. The tapes are held while the project is copied: an act
/// meanwhile waits for the copy.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_as(session: &Session, cx: &wire_weaver::CallContext, path: &str) -> Reply<()> {
    let mut held = project(session)?;
    let project = held.as_mut().expect("checked by project()");
    let saved = Saved::new(file_for(&project.folders, &session.actors, cx, path)?)?;
    if saved.file.try_exists().map_err(|e| io("read", &e))? {
        return Err(CallError::Api(SessionError::Exists));
    }
    {
        let mut tapes = session.tapes();
        tapes.close_runs(session.clock.now()).map_err(tape_error)?;
        tapes.store().map_err(tape_error)?;
        let copy = tapes.captures().transfer(&saved.file, project.session).map_err(|e| copy_error(&e))?;
        *tapes = Tapes::stored(copy, session.record).map_err(tape_error)?;
        session.swapped(&tapes);
    }
    project.settle(Some(saved), None);
    moved(session);
    Ok(())
}

/// What follows the close of a session's project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum After {
    /// An untitled project takes its place: the session was the only one.
    Untitled,
    /// The session ends.
    Ended,
}

/// Closes the project; refused while the session has unsaved changes, unless `discard`. Discarded, a recording stops
/// and the tapes not saved are dropped: those of an untitled project with its folder. A saved project has its
/// comments and markers as they come, so those not saved are taken back in its file.
pub(crate) fn close(session: &Session, discard: bool, after: After) -> Reply<()> {
    let mut project = locked(&session.project);
    if !discard {
        unsaved_refused(session)?;
    }
    let (captures, scratch) = match after {
        After::Untitled => {
            fresh(project.as_mut(), session.tapes().captures().session()).map(|(captures, scratch)| (Some(captures), scratch))?
        }
        After::Ended => (None, None),
    };
    let saved = project.as_ref().is_some_and(|project| !project.untitled_now());
    if let Err(error) = close_tapes(session, saved, captures) {
        // The new untitled project goes unused.
        if let Some(scratch) = scratch {
            Project::remove(&scratch);
        }
        return Err(error);
    }
    if let Some(project) = project.as_mut() {
        after_close(project, after, scratch);
    }
    moved(session);
    Ok(())
}

/// Stops the recording of `session` and closes its tapes' runs. A `saved` project takes back what it did not save;
/// `captures`, when given, replace the tapes.
fn close_tapes(session: &Session, saved: bool, captures: Option<Captures>) -> Reply<()> {
    let mut tapes = session.tapes();
    let now = session.clock.now();
    tapes.stop_recording(now);
    session.settled(&tapes);
    tapes.close_runs(now).map_err(tape_error)?;
    if saved {
        tapes.take_back().map_err(|e| io("taken back", &e))?;
    }
    if let Some(captures) = captures {
        *tapes = Tapes::new(captures, session.record);
        session.swapped(&tapes);
    }
    Ok(())
}

/// Settles `project` after its close: an untitled project takes its place, or an ended untitled one drops its folder.
fn after_close(project: &mut Project, after: After, scratch: Option<PathBuf>) {
    match after {
        After::Untitled => project.settle(None, scratch),
        After::Ended if project.untitled_now() => project.drop_scratch(),
        After::Ended => {}
    }
}

/// The store of a new untitled project: in `project`'s scratch folder, or in memory on `clock` for a session without
/// files.
fn fresh(project: Option<&mut Project>, clock: SessionClock) -> Reply<(Captures, Option<PathBuf>)> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(project) = project {
        let (captures, scratch) = project.untitled().map_err(|e| io("made", &e))?;
        return Ok((captures, Some(scratch)));
    }
    #[cfg(target_arch = "wasm32")]
    let _ = project;
    let captures = Captures::in_memory(clock).map_err(|e| Error::internal(e.to_string()))?;
    Ok((captures, None))
}

/// Whether `a` and `b` are the same file, both resolved; two paths that do not resolve are not.
#[cfg(not(target_arch = "wasm32"))]
fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Refuses while the session has changes not saved.
fn unsaved_refused(session: &Session) -> Reply<()> {
    if session.tapes().unstored() { Err(unsaved()) } else { Ok(()) }
}

/// The refusal of a session with changes not saved.
fn unsaved() -> CallError<SessionError> {
    wrong_state("the session has unsaved changes: save or discard them first")
}

/// Tells the callers that follow the session that its tapes and capture state are others now.
fn moved(session: &Session) {
    session.note(ChangeKind::Tapes);
    session.note(ChangeKind::Capture);
}

/// A file of the project could not be `what`, for `error`, which the log keeps.
pub(crate) fn io(what: &'static str, error: &dyn core::error::Error) -> CallError<SessionError> {
    marks::project_failed(what, error);
    CallError::Api(SessionError::Io)
}

/// The answer to a project file that does not open as a store.
fn open_error(error: &CaptureError) -> CallError<SessionError> {
    use sw_capture::eventfull_store::StoreError;
    marks::project_failed("opened", error);
    let CaptureError::Store(store) = error else {
        return Error::internal(error.to_string()).into();
    };
    CallError::Api(match store {
        StoreError::Io { .. } => SessionError::Io,
        _ => SessionError::NotAProject,
    })
}

/// The answer to a copy of the project that failed.
fn copy_error(error: &CaptureError) -> CallError<SessionError> {
    use sw_capture::eventfull_store::StoreError;
    marks::project_failed("copied", error);
    match error {
        CaptureError::Store(StoreError::Io { .. }) => CallError::Api(SessionError::Io),
        _ => Error::internal(error.to_string()).into(),
    }
}

/// The answer to a change of the tapes that failed.
fn tape_error(error: TapeError) -> CallError<SessionError> {
    match error {
        TapeError::Recording => wrong_state("a recording runs: stop it first"),
        TapeError::TooMany { max } => {
            let max = u32::try_from(max).expect("TAPES_MAX fits a u32");
            CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } })
        }
        other => crate::calls::tape_error(other),
    }
}
