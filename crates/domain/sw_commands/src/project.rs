//! A session's project (PLAT-8): the file its store writes, and opening, saving and closing it.
//!
//! An untitled project keeps its data in RAM ([crate::memory]) until it spills to a scratch project file of its own
//! under the untitled folder, which no agent reaches by a path. A named one writes to its file, `<name>.wwt`, with its
//! folder of files `<name>.files/` beside it ([sw_project_file]). A project opens in a session of its own
//! ([crate::opening]). A save stores the tapes as items of the project and seals it while the runs go on, a recording
//! too; it runs as a job ([crate::saving]). A save under a new name of a project in RAM or spilled moves its file there
//! and goes on in it, its runs too. One of a project opened from disk copies it there and goes on in the copy; it
//! closes the tapes' runs, so it is refused while a recording runs. A project kept as a folder of pieces, saved by 0.28
//! and earlier, opens as any other and is joined into one file at its first save ([crate::joining]).
//!
//! A person's path is used as given. An agent's or a tool's is resolved by [sw_actors::confine] (AI-9): relative to
//! the projects folder, an open anywhere the user can read while the setting `agents.read_anywhere` is on, a save as
//! inside the folder unless `agents.write_anywhere` is on. What it writes is a file of the command's format, and no part
//! of its path begins with a dot. Without `agents.read_anywhere`, a project that refers to a
//! project outside the folder does not open for an agent either. The untitled folder, which holds the unsaved data
//! of other sessions, stays out of an agent's reach whatever the settings. A save writes the file the project was
//! opened from or last saved to; a project opened back from the untitled folder stays untitled. A path without an extension gets [EXTENSION], unless it already names something there: an untitled
//! project spilled under the untitled folder by 0.28 and earlier (PLAT-20) opens or is discarded by that exact path. A session in
//! memory, as on the web, has no file: open and save are unavailable there, and a close of the only session starts
//! a new one in memory.
#![cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the browser keeps no project files (PLAT-6)"))]

use crate::limits;
use crate::marks;
#[cfg(not(target_arch = "wasm32"))]
use crate::open_refused::open_error;
use crate::state::Session;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
#[cfg(not(target_arch = "wasm32"))]
use sw_actors::{Access, Actors};
use sw_api_types::LimitError;
use sw_capture::{CaptureError, Captures, Tick};
use sw_paths::Folders;
use sw_session::{TapeError, Tapes};
use sw_session_api::{ChangeKind, PROJECT_PATH_MAX, SESSION_NAME_MAX, SessionError, SpillNote};
use sw_session_clock::SessionClock;
use sw_session_host::calls::{cut, invalid, wrong_state};
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What a comparison's file stem ends with: [sw_session_api::COMPARE_EXTENSION] without `.wwt`.
const COMPARE_STEM: &str = ".compare";

pub(crate) use sw_session_host::calls::NO_FILES;
pub use sw_session_host::calls::PROJECT_EXTENSION as EXTENSION;

/// What a project command answers.
pub(crate) type Reply<T> = Result<T, CallError<SessionError>>;

/// Why a session on files could not start.
#[derive(Debug)]
pub enum ProjectError {
    /// The untitled project's store in RAM could not be made.
    Store(CaptureError),
}

impl core::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Store(_) => f.write_str("the untitled project could not be made"),
        }
    }
}

impl core::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
        }
    }
}

/// Where the session's project lies on disk.
pub(crate) struct Project {
    folders: Folders,
    /// The session of the app's calls in each project it writes: the record's first bytes.
    session: u64,
    /// The record of the session, which names its scratch files.
    record: [u8; 16],
    /// The session's clock, on which its projects place their runs.
    clock: SessionClock,
    /// The file it was opened from or last saved to; none while it is untitled.
    saved: Option<Saved>,
    /// The scratch file the untitled project spilled to, until it is saved elsewhere or closed.
    scratch: Option<PathBuf>,
    /// When and why the untitled project spilled to `scratch`.
    spill: Option<SpillNote>,
    /// Scratch files the session named, each spill in a file of its own.
    made: u32,
    /// The project was closed with its session: nothing of it is kept to be recovered.
    ended: bool,
    /// Another process writes the file: opened to read, it follows the file and takes no change.
    read_only: bool,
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
    pub(crate) fn new(file: PathBuf) -> Reply<Self> {
        let path = file.to_str().and_then(|path| MaxLen::new(path.to_owned()).ok());
        let path = path.ok_or_else(|| invalid(0, "the project's path is too long or not text"))?;
        let stem = file.file_stem().map_or_else(Default::default, |stem| stem.to_string_lossy().into_owned());
        // A comparison's tab says it compares; its name drops `.compare` (PLAT-32).
        let stem = stem.strip_suffix(COMPARE_STEM).unwrap_or(&stem);
        // A long file name shows its start; the path holds all of it.
        let name = MaxLen::new(cut(stem, SESSION_NAME_MAX).to_owned()).expect("cut to SESSION_NAME_MAX");
        Ok(Self { file, path, name })
    }

    /// The project file.
    pub(crate) fn file(&self) -> &Path {
        &self.file
    }
}

impl Project {
    /// The project of a session in `folders`, of the session with `record` whose time 0 is `wall_zero` in UTC;
    /// untitled until [Self::untitled].
    pub(crate) fn new(folders: Folders, record: [u8; 16], wall_zero: Tick) -> Self {
        Self {
            folders,
            session: limits::app_session(record),
            record,
            clock: SessionClock::new(record, wall_zero),
            saved: None,
            scratch: None,
            spill: None,
            made: 0,
            ended: false,
            read_only: false,
        }
    }

    /// Another process writes the project's file: the session follows it and refuses every change.
    pub(crate) fn read_only(&self) -> bool {
        self.read_only
    }

    /// The app's folders the project lies in.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn folders(&self) -> &Folders {
        &self.folders
    }

    /// The session of the app's calls in each project it writes.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn app_session(&self) -> u64 {
        self.session
    }

    /// The file the project was opened from or last saved to.
    pub(crate) fn saved(&self) -> Option<&Saved> {
        self.saved.as_ref()
    }

    /// Whether the project was opened from or last saved to `file`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn holds(&self, file: &Path) -> bool {
        let saved = self.saved.as_ref().map(Saved::file);
        saved.into_iter().chain(self.scratch.as_deref()).any(|held| same_file(held, file))
    }

    /// The file the project was opened from or last saved to.
    pub(crate) fn saved_file(&self) -> Option<&Path> {
        self.saved.as_ref().map(Saved::file)
    }

    /// The scratch file the untitled project lies in, spilled or recovered.
    pub(crate) fn scratch(&self) -> Option<&Path> {
        self.scratch.as_deref()
    }

    /// A new scratch project file for the untitled project to spill to, `<record>-<n>.wwt`, not made yet and free
    /// with its folder of files; the untitled folder it lies in is made.
    ///
    /// # Errors
    ///
    /// The I/O error that kept the untitled folder from being made or a name from being looked up.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn spill_file(&mut self) -> std::io::Result<PathBuf> {
        let hex: String = self.record.iter().map(|byte| format!("{byte:02x}")).collect();
        let untitled = self.folders.untitled();
        std::fs::create_dir_all(&untitled)?;
        loop {
            let file = untitled.join(format!("{hex}-{}.{EXTENSION}", self.made));
            self.made += 1;
            if sw_project_file::is_free(&file)? {
                return Ok(file);
            }
        }
    }

    /// The untitled project spilled to `file`, as `note` says; `None` for a spill at the end of its session. The
    /// scratch file before, which the spill moved, goes with what it left.
    pub(crate) fn spilled(&mut self, file: PathBuf, note: Option<SpillNote>) {
        self.drop_scratch();
        self.scratch = Some(file);
        self.spill = note;
    }

    /// When and why the untitled project spilled to the scratch file it lies in.
    pub(crate) fn spill_note(&self) -> Option<SpillNote> {
        self.spill
    }

    /// The session goes on in `saved`, or untitled in `scratch`, written by this process: the scratch file before is
    /// removed, with its folder of files.
    pub(crate) fn settle(&mut self, saved: Option<Saved>, scratch: Option<PathBuf>) {
        self.drop_scratch();
        self.saved = saved;
        self.scratch = scratch;
        self.read_only = false;
    }

    /// Goes on in `opened`, the file it was just opened from. One of the untitled folder stays untitled: Save asks for
    /// a name, never writes there. One another process writes (`read_only`) is that process's scratch file, never this
    /// session's to remove.
    #[cfg(not(target_arch = "wasm32"))]
    fn keep_in(&mut self, opened: Saved, read_only: bool) -> Reply<()> {
        if !read_only && sw_actors::lies_in(&self.folders.untitled(), opened.file()).map_err(|e| io("read", &e))? {
            self.settle(None, Some(opened.file));
        } else {
            self.settle(Some(opened), None);
        }
        self.read_only = read_only;
        Ok(())
    }

    /// Whether `tapes`, the project's, hold what no named project has: changes not stored, or anything at all in a
    /// scratch file, which a close removes.
    pub(crate) fn unsaved(&self, tapes: &Tapes) -> bool {
        tapes.unstored() || (self.scratch.is_some() && tapes.holds_something())
    }

    /// Removes the scratch file of the untitled project and its folder of files; one that stays is logged. A file a
    /// spill or a save moved away is gone already.
    pub(crate) fn drop_scratch(&mut self) {
        self.spill = None;
        if let Some(file) = self.scratch.take() {
            Self::remove(&file);
        }
    }

    /// Whether the project was closed with its session.
    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    /// Whether the project is untitled.
    pub(crate) fn untitled_now(&self) -> bool {
        self.saved.is_none()
    }

    /// Removes the scratch project `file` and its folder of files; one that stays is logged.
    fn remove(file: &Path) {
        if let Err(error) = sw_project_file::remove(file) {
            marks::scratch_kept(&error);
        }
    }
}

/// The file `path` names for the caller of `cx` to `access`, a project file in `folders`: see the module.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn file_for(folders: &Folders, actors: &Actors, by: (&wire_weaver::CallContext, Access), path: &str) -> Reply<PathBuf> {
    file_named(folders, actors, by, Named { path, extension: EXTENSION, arg: 0 })
}

/// A file a command names.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Named<'a> {
    pub path: &'a str,
    /// The extension of what the command reads or writes.
    pub extension: &'a str,
    /// The argument that holds the path, from 0.
    pub arg: u8,
}

/// The file `path` names for the caller of `cx` to `access`, a relative one in the projects folder of `folders`; one
/// that names no file there and has no extension takes `extension`. Who is no person writes a file of that extension
/// alone ([sw_actors::confine_file]).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn file_named(
    folders: &Folders,
    actors: &Actors,
    (cx, access): (&wire_weaver::CallContext, Access),
    Named { path, extension, arg }: Named<'_>,
) -> Reply<PathBuf> {
    let caller = sw_session_host::calls::connection(cx);
    let me = actors.me(caller).map_err(|e| Error::denied(e.to_string()))?;
    let folder = folders.projects();
    std::fs::create_dir_all(&folder).map_err(|e| io("made", &e))?;
    let refused = |why: sw_actors::PathRefused| not_named(&why, arg);
    let file = confined_file((me.kind, (actors.reach(), access)), &folder, (path, extension)).map_err(refused)?;
    if me.kind != sw_api_types::ActorKind::Person && sw_export_programs::is_the_persons(folders, &file).map_err(refused)? {
        return Err(CallError::Api(SessionError::PathRefused));
    }
    Ok(file)
}

/// The file that a caller of `kind` names by `path`, as far as its reach goes: see [file_named].
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn confined_file(
    (kind, reach): (sw_api_types::ActorKind, (sw_actors::Reach, Access)),
    folder: &Path,
    (path, extension): (&str, &str),
) -> Result<PathBuf, sw_actors::PathRefused> {
    let confined = |path: &str| sw_actors::confine_file(kind, reach, folder, (path, extension));
    // Confined before the disk is looked at: a path refused says nothing about what lies there.
    let mut file = confined(path)?;
    if file.extension().is_none() && !file.exists() {
        let named = Path::new(path).with_extension(extension);
        file = confined(named.to_str().expect("a path made of text and the extension is text"))?;
    }
    Ok(file)
}

/// The answer to a path in argument `arg` that was refused, with the reason where its name is at fault.
#[cfg(not(target_arch = "wasm32"))]
fn not_named(refused: &sw_actors::PathRefused, arg: u8) -> CallError<SessionError> {
    marks::path_refused(refused);
    if refused.is_name() {
        invalid(arg, &refused.to_string())
    } else {
        CallError::Api(SessionError::PathRefused)
    }
}

/// The places the projects that a project opened for the caller of `cx` refers to must lie in: the projects folder for an
/// agent or a tool that does not read anywhere, those of [crate::far_reads] for an agent on another PC that would ask, none
/// for anyone else.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn references_in(
    process: &crate::process::Process,
    folders: &Folders,
    cx: &wire_weaver::CallContext,
) -> Reply<Option<Vec<PathBuf>>> {
    let actors = &process.actors;
    let me_on = sw_session_host::calls::connection(cx);
    let me = actors.me(me_on).map_err(|e| Error::denied(e.to_string()))?;
    let confined = me.kind != sw_api_types::ActorKind::Person && !actors.reach().read_anywhere;
    if confined {
        return Ok(Some(vec![folders.projects()]));
    }
    Ok(crate::far_reads::references_in(process, folders, cx))
}

/// Refuses `captures` when a project it refers to, at any depth, was found in none of `places`, folders or files.
#[cfg(not(target_arch = "wasm32"))]
fn references_inside(captures: &Captures, places: &[PathBuf]) -> Reply<()> {
    let refused = |refused: &sw_actors::PathRefused| {
        marks::path_refused(refused);
        CallError::Api(SessionError::PathRefused)
    };
    for reference in captures.store().references() {
        let Some(found) = reference.found else { continue };
        let mut is_inside = false;
        for place in places {
            is_inside = is_inside || sw_actors::lies_in(place, &found).map_err(|e| refused(&e))?;
        }
        if !is_inside {
            return Err(refused(&sw_actors::PathRefused::Reference));
        }
    }
    Ok(())
}

/// The untitled project of a new session with `record`, in RAM within `limits` until it spills under `folders`.
///
/// # Errors
///
/// [ProjectError] when the store cannot be made.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn untitled(
    folders: &Folders,
    (record, wall_zero): ([u8; 16], Tick),
    limits: &limits::Limits,
) -> Result<(Tapes, Project), ProjectError> {
    let project = Project::new(folders.clone(), record, wall_zero);
    let captures = limits::store(limits, record, project.clock).map_err(ProjectError::Store)?;
    Ok((Tapes::new(captures, record), project))
}

/// The project at `file` for a new session with `record` whose time 0 is `wall_zero` in UTC, its tapes as stored
/// there. A project it refers to must lie in one of `references_in`, when given, or among its own files.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn opened(
    folders: &Folders,
    (record, wall_zero): ([u8; 16], Tick),
    (file, references_in): (PathBuf, Option<&[PathBuf]>),
) -> Reply<(Tapes, Project)> {
    if !file.try_exists().map_err(|e| io("read", &e))? {
        return Err(CallError::Api(SessionError::NotFound));
    }
    let saved = Saved::new(file)?;
    let mut project = Project::new(folders.clone(), record, wall_zero);
    let (captures, read_only) = match Captures::open(&saved.file, project.session, project.clock) {
        Err(error) if error.locked() => (Captures::open_read(&saved.file, project.session, project.clock), true),
        opened => (opened, false),
    };
    let captures = captures.map(limits::carrying).map_err(|e| open_error(&e))?;
    if let Some(places) = references_in {
        references_inside(&captures, &[places, &[sw_project_file::files_dir(&saved.file)]].concat())?;
    }
    let tapes = Tapes::stored(captures, record).map_err(tape_error)?;
    // what a crash in the middle of an import left
    tapes.take_back_left_over();
    project.keep_in(saved, read_only)?;
    Ok((tapes, project))
}

/// The project of another PC that `shown` reads, for a new session with `record` whose time 0 is `wall_zero` in UTC. It is
/// opened to read and followed as it grows; it waits for the other PC (SHR-2).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn shared(
    folders: &Folders,
    (record, wall_zero): ([u8; 16], Tick),
    crate::share::Shown { files, project: file, title }: crate::share::Shown,
) -> Reply<(Tapes, Project)> {
    let saved = Saved {
        name: MaxLen::new(cut(&title, SESSION_NAME_MAX).to_owned()).expect("cut to SESSION_NAME_MAX"),
        ..Saved::new(file)?
    };
    let mut project = Project::new(folders.clone(), record, wall_zero);
    let captures = Captures::open_read_from(files, &saved.file, project.session, project.clock);
    let captures = captures.map(limits::carrying).map_err(|e| open_error(&e))?;
    let tapes = Tapes::stored(captures, record).map_err(tape_error)?;
    project.settle(Some(saved), None);
    project.read_only = true;
    Ok((tapes, project))
}

/// A new project at `file`, with no tapes, for a new session with `record` whose time 0 is `wall_zero` in UTC: a
/// comparison's (PLAT-32).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn created(folders: &Folders, (record, wall_zero): ([u8; 16], Tick), file: PathBuf) -> Reply<(Tapes, Project)> {
    let saved = Saved::new(file)?;
    let mut project = Project::new(folders.clone(), record, wall_zero);
    let captures = Captures::open(&saved.file, project.session, project.clock);
    let captures = captures.map(limits::carrying).map_err(|e| open_error(&e))?;
    project.settle(Some(saved), None);
    Ok((Tapes::new(captures, record), project))
}

/// A copy at `to` of the project file on disk that `captures` write, its runs closed, opened to write.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn copied(captures: &Captures, to: &Path, app_session: u64) -> Reply<Captures> {
    captures.transfer(to, app_session).map(limits::carrying).map_err(|e| copy_error(&e))
}

/// Removes the project at `to`, a copy not taken or a project left: its file, or folder of pieces, and its folder of
/// files; one that stays is logged.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn discard(to: &Path) {
    if let Err(error) = sw_project_file::remove(to) {
        marks::scratch_kept(&error);
    }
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
    closable(session, project.as_ref(), discard)?;
    let captures = match after {
        After::Untitled => Some(fresh(session)?),
        After::Ended => None,
    };
    let saved = project.as_ref().is_some_and(|project| !project.untitled_now() && !project.read_only());
    close_tapes(session, saved, captures)?;
    #[cfg(not(target_arch = "wasm32"))]
    session.outside.clear();
    if let Some(project) = project.as_mut() {
        after_close(project, after);
    }
    if after == After::Untitled {
        session.forget_name();
    }
    moved(session);
    Ok(())
}

/// Refuses a close of the project of `session` as [close] does.
pub(crate) fn may_close(session: &Session, discard: bool) -> Reply<()> {
    closable(session, locked(&session.project).as_ref(), discard)
}

/// Refuses a close of `project` while a save of it runs, to its file or to a page's, or while it has unsaved changes,
/// unless `discard`.
fn closable(session: &Session, project: Option<&Project>, discard: bool) -> Reply<()> {
    #[cfg(not(target_arch = "wasm32"))]
    if crate::saving::runs(session) {
        return Err(crate::saving::busy());
    }
    if session.page_saving.load(Ordering::Acquire) {
        return Err(crate::page_files::busy());
    }
    if discard { Ok(()) } else { unsaved_refused(session, project) }
}

/// Stops the recording of `session` and closes its tapes' runs. A `saved` project takes back what it did not save, its
/// runs too; `captures`, when given, replace the tapes. The store they lay in closes.
fn close_tapes(session: &Session, saved: bool, captures: Option<Captures>) -> Reply<()> {
    // the sound cards' takes place their runs before the runs close, through the tapes (DEV-19)
    #[cfg(not(target_arch = "wasm32"))]
    sw_recording::sound_take::stop(session);
    let mut tapes = session.tapes();
    let now = session.clock.now();
    tapes.stop_recording(now);
    session.settled(&tapes);
    tapes.close_runs(now).map_err(tape_error)?;
    if saved {
        tapes.take_back().map_err(|e| io("taken back", &e))?;
        tapes.drop_unsaved_runs().map_err(tape_error)?;
    }
    let left = tapes.captures().clone();
    if let Some(captures) = captures {
        *tapes = Tapes::new(captures, session.record);
    }
    session.swapped(&tapes);
    let sounds = tapes.sounds_chosen();
    drop(tapes);
    session.view().set_sounds(sounds);
    session.leave(&left);
    Ok(())
}

/// Settles `project` after its close: an untitled project takes its place, or an ended untitled one drops its folder.
fn after_close(project: &mut Project, after: After) {
    match after {
        After::Untitled => project.settle(None, None),
        After::Ended => {
            project.ended = true;
            if project.untitled_now() {
                project.drop_scratch();
            }
        }
    }
}

/// The store in RAM of a new untitled project of `session`, on a clock of its own, never the one the project it
/// held before leaves behind: the two could not be compared else (PLAT-35).
fn fresh(session: &Session) -> Reply<Captures> {
    let limits = *locked(&session.limits);
    let wall_zero = session.clock.wall_zero();
    let generation = session.stores.load(Ordering::Acquire);
    let clock = SessionClock::new(fresh_record(session.record, generation), wall_zero);
    limits::store(&limits, session.record, clock).map_err(|e| Error::internal(e.to_string()).into())
}

/// `record` with a salt of `generation` mixed into its last 4 bytes, so each project the session goes on untitled
/// with gets a clock the one before it did not have.
fn fresh_record(record: [u8; 16], generation: u64) -> [u8; 16] {
    let salt = u32::try_from(generation).unwrap_or(u32::MAX).wrapping_add(1);
    let last = u32::from_le_bytes(record[12..].try_into().expect("4 bytes"));
    let mut own = record;
    own[12..].copy_from_slice(&(last ^ salt).to_le_bytes());
    own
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
fn unsaved_refused(session: &Session, project: Option<&Project>) -> Reply<()> {
    let tapes = session.tapes();
    let changed = project.map_or_else(|| tapes.unstored(), |project| project.unsaved(&tapes));
    if changed || session.has_typed() { Err(unsaved()) } else { Ok(()) }
}

/// The refusal of a session with changes not saved.
fn unsaved() -> CallError<SessionError> {
    wrong_state("the session has unsaved changes: save or discard them first")
}

/// Tells the callers that follow the session that its tapes, capture state, storage and data are others now.
pub(crate) fn moved(session: &Session) {
    session.note(ChangeKind::Tapes);
    session.note(ChangeKind::Capture);
    session.note(ChangeKind::Storage);
    session.note(ChangeKind::Data);
}

/// A file of the project could not be `what`, for `error`, which the log keeps.
pub(crate) fn io(what: &'static str, error: &dyn core::error::Error) -> CallError<SessionError> {
    marks::project_failed(what, error);
    CallError::Api(SessionError::Io)
}

/// The answer to a copy of the project that failed.
pub(crate) fn copy_error(error: &CaptureError) -> CallError<SessionError> {
    use sw_capture::eventfull_store::StoreError;
    marks::project_failed("copied", error);
    match error {
        CaptureError::Store(StoreError::Io { .. }) => CallError::Api(SessionError::Io),
        _ => Error::internal(error.to_string()).into(),
    }
}

/// The answer to a change of the tapes that failed.
pub(crate) fn tape_error(error: TapeError) -> CallError<SessionError> {
    match error {
        TapeError::Recording => wrong_state("a recording runs: stop it first"),
        TapeError::TooMany { max } => {
            let max = u32::try_from(max).expect("TAPES_MAX fits a u32");
            CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } })
        }
        other => sw_session_host::calls::tape_error(other),
    }
}
