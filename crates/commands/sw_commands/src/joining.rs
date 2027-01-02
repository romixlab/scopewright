//! A project kept as a folder of piece files, as Scopewright 0.28 and earlier saved one, made one project file under its
//! own name at its first save (PLAT-54).
//!
//! The session's store closes, and eventfull joins the pieces into a hidden file beside the folder and reads it back
//! ([Captures::join_into]). The folder steps aside under a hidden name, the file takes the project's name, the session
//! goes on in it, and the folder goes to the trash ([Trash]). A step that fails undoes the ones before it and opens
//! the folder again, so the project stays whole either way. The finished unsaved results go along to the store the
//! session goes on in (TL-278). The project's folder of files, `<name>.files/`, is the
//! file's as it was the folder's.
//!
//! A project saved from memory goes on in its new file as one opened from it ([opened_in_place], REC-27).

use crate::closing;
use crate::limits::carrying;
use crate::marks;
use crate::project::{self, NO_FILES, Project};
use crate::state::Session;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use sw_api_types::ActorId;
use sw_capture::eventfull_store::UnsavedRuns;
#[cfg(feature = "test-support")]
use sw_capture::eventfull_store::{Refused, StoreError};
use sw_capture::{CaptureError, Captures};
use sw_jobs::Host as _;
use sw_paths::Trash;
use sw_session::Tapes;
use sw_session_api::{ChangeKind, JobId, JobInfoOwned, JobStateOwned, SessionError};
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};

/// The most names a folder put in the app's own trash tries before it gives up: `<name>`, then `<name>-1` and on.
const TRASH_NAMES_MAX: u32 = 1000;

/// How often a project is opened again to write before the session goes on without.
const OPENS_MAX: u32 = 3;

/// What a join answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Whether `captures` write a project kept as a folder of pieces: one a save joins into one file.
pub(crate) fn is_folder(captures: &Captures) -> bool {
    captures.store().path().is_some_and(sw_project_file::is_folder)
}

/// Joins the folder project that `captures`, the session's tapes', write into one project file under its name, and
/// goes on in it with tapes stored there; does nothing for a project of one file. The runs must be closed.
///
/// # Errors
///
/// Why the folder could not be joined or the file not take its name; the session goes on in the folder then.
pub(crate) fn join(session: &Session, captures: &Captures) -> Reply<()> {
    let Some(folder) = captures.store().path().filter(|path| sw_project_file::is_folder(path)).map(Path::to_path_buf) else {
        return Ok(());
    };
    let (app_session, trash) = {
        let project = locked(&session.project);
        let project = project.as_ref().ok_or_else(|| Error::unavailable(NO_FILES))?;
        (project.app_session(), project.folders().trash().clone())
    };
    let (joining, aside) = (hidden(&folder, "joining"), hidden(&folder, "pieces"));
    // a join cut short before left it
    sw_project_file::gone(std::fs::remove_file(&joining)).map_err(|e| project::io("cleared", &e))?;
    let back = Again { path: &folder, app_session };
    // the join closes the store, and its unsaved runs with it
    let unsaved = captures.store().take_unsaved();
    if let Err(error) = captures.join_into(&joining) {
        let mut project = locked(&session.project);
        reopen((session, project.as_mut(), session.tapes()), back, (captures, unsaved))?;
        return Err(project::copy_error(&error));
    }
    let opened = take_name(&folder, &aside, &joining)
        .map_err(|e| project::io("renamed", &e))
        .and_then(|()| Captures::open(&folder, app_session, captures.session()).map_err(|e| project::copy_error(&e)))
        .map(carrying);
    let joined = match opened {
        Ok(joined) => joined,
        Err(error) => {
            give_name_back(&folder, &aside, &joining);
            let mut project = locked(&session.project);
            reopen((session, project.as_mut(), session.tapes()), back, (captures, unsaved))?;
            return Err(error);
        }
    };
    let joined = Tapes::stored(joined, session.record).map_err(project::tape_error)?;
    go_on((session, session.tapes()), joined, (captures, unsaved));
    marks::pieces_joined();
    if let Err(error) = to_trash(&trash, &aside) {
        marks::pieces_kept(&*error);
    }
    Ok(())
}

/// The hidden name beside `folder` for its `what`: `.<name>.<what>`.
fn hidden(folder: &Path, what: &str) -> PathBuf {
    let name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    folder.with_file_name(format!(".{name}.{what}"))
}

/// Moves `folder` to `aside` and the joined file `joining` to the folder's name; a rename that fails undoes the one
/// before it and removes the joined file.
fn take_name(folder: &Path, aside: &Path, joining: &Path) -> io::Result<()> {
    if let Err(error) = std::fs::rename(folder, aside) {
        _ = std::fs::remove_file(joining);
        return Err(error);
    }
    if let Err(error) = std::fs::rename(joining, folder) {
        _ = std::fs::rename(aside, folder);
        _ = std::fs::remove_file(joining);
        return Err(error);
    }
    Ok(())
}

/// Undoes [take_name] when the joined file did not open: the folder gets its name back, the file goes.
fn give_name_back(folder: &Path, aside: &Path, joining: &Path) {
    if !aside.exists() {
        // take_name undid itself
        return;
    }
    let back = std::fs::rename(folder, joining).and_then(|()| std::fs::rename(aside, folder));
    match back {
        Ok(()) => _ = std::fs::remove_file(joining),
        Err(error) => marks::pieces_kept(&error),
    }
}

/// The session, whose tapes are `now`, goes on in `tapes`, whose store takes the results `unsaved` off the one of `left`, which it
/// leaves.
fn go_on((session, mut now): (&Session, MutexGuard<'_, Tapes>), mut tapes: Tapes, (left, unsaved): (&Captures, UnsavedRuns)) {
    sw_jobs::adopt_unsaved(tapes.captures(), unsaved, session.memory_max());
    tapes.go_on_from(&mut now);
    *now = tapes;
    session.swapped(&now);
    drop(now);
    session.leave(left);
}

/// The project to open again, for the app's session `app_session`.
#[derive(Clone, Copy)]
struct Again<'a> {
    path: &'a Path,
    app_session: u64,
}

impl Again<'_> {
    /// Opens the project to write on the clock of `closed`, the store it had: [OPENS_MAX] tries, as another program may hold the
    /// file for a moment. Then to read, so the person still sees it. Tells whether it is open to read alone.
    fn open(self, session: &Session, closed: &Captures) -> Result<(Captures, bool), CaptureError> {
        for _ in 0..OPENS_MAX {
            match opens(session).and_then(|()| Captures::open(self.path, self.app_session, closed.session())) {
                Ok(opened) => return Ok((carrying(opened), false)),
                Err(error) => marks::project_failed("opened again", &error),
            }
        }
        opens(session)?;
        Ok((carrying(Captures::open_read(self.path, self.app_session, closed.session())?), true))
    }
}

/// Fails as often as a test asked for it.
#[cfg(feature = "test-support")]
fn opens(session: &Session) -> Result<(), CaptureError> {
    use core::sync::atomic::Ordering;
    let taken = session.opens_fail.try_update(Ordering::AcqRel, Ordering::Acquire, |left| left.checked_sub(1));
    taken.map_or(Ok(()), |_| Err(CaptureError::Store(StoreError::Refused(Refused::ProjectClosed))))
}

#[cfg(not(feature = "test-support"))]
#[expect(clippy::unnecessary_wraps, reason = "a test makes it fail")]
fn opens(_session: &Session) -> Result<(), CaptureError> {
    Ok(())
}

#[cfg(feature = "test-support")]
impl crate::commands::Commands {
    /// The next `times` opens of a project that a session saved fail: three to write, then the one to read.
    pub fn fail_opens(&self, times: u32) {
        for session in self.process.sessions() {
            session.opens_fail.store(times, core::sync::atomic::Ordering::Release);
        }
    }
}

/// Opens the project `again` for the session, whose tapes are `now` and whose store `captures` closed, and gives it the results
/// `unsaved` taken off that one. A store still open holds the project: the session goes on in it, and it gets them back.
///
/// The session never stays on a closed store, where a recording would go nowhere. A project that does not open to write is shown
/// open to read; one that does not open at all leaves the session a new untitled project, and stays on the disk as it is.
///
/// # Errors
///
/// [SessionError::NotOpenedAgain] when the session does not write into the project any more.
fn reopen(
    (session, mut project, mut now): (&Session, Option<&mut Project>, MutexGuard<'_, Tapes>),
    again: Again<'_>,
    (captures, unsaved): (&Captures, UnsavedRuns),
) -> Reply<()> {
    if captures.is_open() {
        sw_jobs::adopt_unsaved(captures, unsaved, session.memory_max());
        return Ok(());
    }
    let opened = again.open(session, captures).map_err(|error| error.to_string());
    let stored = opened.and_then(|(opened, reads)| {
        let tapes = Tapes::stored(opened, session.record).map_err(|error| error.to_string())?;
        Ok((tapes, reads))
    });
    match stored {
        Ok((tapes, false)) => {
            go_on((session, now), tapes, (captures, unsaved));
            return Ok(());
        }
        Ok((tapes, true)) => {
            if let Some(project) = &mut project {
                project.only_read();
            }
            // nothing is written there, so the unsaved results end with the store they were in
            *now = tapes;
        }
        Err(error) => {
            logweaver_marks::error!(name: "project.gone", "the project did not open again: {why}", why: str = &error);
            *now = Tapes::new(closing::fresh(session)?, session.record);
            if let Some(project) = &mut project {
                project.leave_behind();
            }
            session.forget_name();
        }
    }
    session.swapped(&now);
    drop(now);
    session.leave(captures);
    session.note(ChangeKind::Sessions);
    Err(CallError::Api(SessionError::NotOpenedAgain))
}

/// Goes on in the project file that the store of `session` moved to, as one opened from that file: a store made in memory lets
/// nothing go by a keep rule once it moved (REC-27). Call it from the save `job` once the tapes are stored and sealed. It does
/// nothing while anything is written, by a recording, another job, a script or a caller that fills a table: a later save does.
/// What was still computed is computed again there, as jobs of `actor`.
///
/// # Errors
///
/// As [reopen]: the save itself is done.
pub(crate) fn opened_in_place(session: &Arc<Session>, (job, actor): (JobId, ActorId)) -> Reply<()> {
    let is_other = |info: &JobInfoOwned| info.id != job && info.state == JobStateOwned::Running;
    if session.work.jobs().list().any(is_other) {
        return Ok(());
    }
    // held until the session has the other store, so no edit and no recording falls between the two
    let mut project = locked(&session.project);
    let app_session = project.as_ref().map(Project::app_session);
    let tapes = session.tapes();
    let left = tapes.captures().clone();
    let (Some(app_session), Some(file)) = (app_session, left.spilled_to()) else {
        return Ok(());
    };
    if tapes.recording().is_some() || tapes.unstored() || is_written(&left) {
        return Ok(());
    }
    let unsaved = left.store().take_unsaved();
    project::close(&left);
    let again = Again { path: &file, app_session };
    reopen((session, project.as_mut(), tapes), again, (&left, unsaved))?;
    drop(project);
    sw_jobs::recipes::resume((session, actor));
    Ok(())
}

/// Whether a run of `captures` is written now; so taken for one whose runs cannot be read.
fn is_written(captures: &Captures) -> bool {
    let store = captures.store();
    store.snapshot().map_or(true, |shown| shown.runs.keys().any(|run| store.is_written(*run)))
}

/// Puts `path` in `trash`: the system's, or the app's own folder under a name not taken there.
pub(crate) fn to_trash(trash: &Trash, path: &Path) -> Result<(), Box<dyn core::error::Error>> {
    let dir = match trash {
        Trash::System => return Ok(trash::delete(path)?),
        Trash::Folder(dir) => dir,
    };
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let name = name.trim_start_matches('.');
    for n in 0..TRASH_NAMES_MAX {
        let target = if n == 0 { dir.join(name) } else { dir.join(format!("{name}-{n}")) };
        if std::fs::symlink_metadata(&target).is_err() {
            return Ok(std::fs::rename(path, target)?);
        }
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists).into())
}
