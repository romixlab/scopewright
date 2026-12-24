//! `session.project.save` and `session.project.save_as` as a job of the session (PLAT-8): a save runs on a task of its
//! own, the call answers once it ends, and `session.jobs.list` shows how far it got.
//!
//! A call of the window's own is polled from its frames, so the save never runs there. It takes the tapes' lock only
//! to store them and close or seal their runs, and the project's only to read where it goes and to settle there: the
//! store's files are sealed, moved and copied with neither held, so the window reads the session all along, and a
//! recording and the acts go on. One save runs at a time. It waits for a spill to the untitled folder that runs; a
//! spill does not start while it runs, and a close is refused meanwhile. A save runs to its end: half of one would
//! leave the session neither here nor there.
//!
//! A copy of a project on disk closes its runs, copies the store, then opens the copy in place of the tapes, takes the
//! finished unsaved results along (TL-278) and closes the store it left. Was
//! anything written to the tapes during the copy, the copy is made again with the tapes held, so nothing is lost.
//!
//! A project kept as a folder of pieces, saved by 0.28 and earlier, is joined into one file under its name first
//! ([crate::joining]): at a save once no recording runs, and before a copy.

use crate::calls::{connection, wrong_state};
use crate::joining;
use crate::lock::locked;
use crate::project::{self, NO_FILES, Saved};
use crate::spilling::Claim;
use crate::state::Session;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_actors::Access;
use sw_api_types::{ActorId, LimitError, SessionTime};
use sw_capture::{Captures, project_file};
use sw_jobs::recipes::Recipes;
use sw_jobs::{Ended, Host as _};
use sw_layouts::Layout;
use sw_session::Tapes;
use sw_session_api::{ChangeKind, JOBS_MAX, JobId, JobStateOwned, SessionError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_si::Permille;

/// The job of `session.project.save`.
pub(crate) const SAVE: &str = "session.project.save";
/// The job of `session.project.save_as`.
pub(crate) const SAVE_AS: &str = "session.project.save_as";
/// The task a save runs on.
pub const TASK: &str = "sw-save";

/// The steps of a save, as its job shows them, and how far each is into it.
const STORING: (&str, u16) = ("storing the tapes", 0);
const SEALING: (&str, u16) = ("sealing the project", 200);
const MOVING: (&str, u16) = ("moving the project", 400);
const COPYING: (&str, u16) = ("copying the project", 400);
const JOINING: (&str, u16) = ("joining the project's pieces into one file", 300);
const OPENING: (&str, u16) = ("opening the copy", 900);

/// What a save answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Where a save writes.
enum To {
    /// The file the project was opened from or last saved to.
    Same,
    /// A new project file, resolved for the caller.
    New(PathBuf),
}

/// Saves `session`'s project as a job of the caller of `cx`: to its own file, or to a new one at `path` where it goes
/// on, keeping `layout` as its own where there is one. Answers once the job ends; a path the caller may not write is
/// refused before the job starts.
pub(crate) async fn save(session: &Arc<Session>, cx: &CallContext, (path, layout): (Option<&str>, Option<Layout>)) -> Reply<()> {
    let me = session.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let (command, to) = match path {
        None => (SAVE, To::Same),
        Some(path) => (SAVE_AS, To::New(file_for(session, cx, path)?)),
    };
    let job = start(session, command, me.id)?;
    let actor = me.id;
    let (answer, answered) = futures_channel::oneshot::channel();
    let task = Arc::clone(session);
    // one save runs at a time, so it is free here
    let claim = Claim::new(session, |session| &session.saving);
    let work = Box::pin(async move {
        let saved = match task.spilling.ended().await {
            Ok(()) => run(&task, (to, layout.as_ref()), (job, actor)).await,
            Err(error) => Err(error),
        };
        // before the job ends, which lets the next save start
        drop(claim);
        ended(&task, job, &saved);
        // A caller gone meanwhile finds the save in the job.
        answer.send(saved).ok();
    });
    if let Err(error) = session.tasks.spawn(TASK, work) {
        session.work.jobs().end(job, Ended::Failed("no task started"));
        session.note(ChangeKind::Jobs);
        return Err(project::io("saved", &error));
    }
    session.note(ChangeKind::Jobs);
    answered.await.map_err(|gone| Error::internal(gone.to_string()))?
}

/// The project file `path` names for the caller of `cx` to write.
fn file_for(session: &Session, cx: &CallContext, path: &str) -> Reply<PathBuf> {
    let project = locked(&session.project);
    let project = project.as_ref().ok_or_else(|| Error::unavailable(NO_FILES))?;
    project::file_for(project.folders(), &session.actors, (cx, Access::Write), path)
}

/// Whether a save of `session` runs.
pub(crate) fn runs(session: &Session) -> bool {
    session.work.jobs().list().any(|job| is_save(&job.path) && job.state == JobStateOwned::Running)
}

/// Whether job `id` of `session` is a save that runs, which runs to its end.
pub(crate) fn uncancellable(session: &Session, id: JobId) -> bool {
    let jobs = session.work.jobs();
    jobs.get(id).is_some_and(|job| is_save(&job.path) && job.state == JobStateOwned::Running)
}

/// The refusal of a call that waits for the save that runs.
pub(crate) fn busy() -> CallError<SessionError> {
    wrong_state("a save runs: wait for it to end")
}

fn is_save(path: &str) -> bool {
    path == SAVE || path == SAVE_AS
}

/// Starts the job of `command` for `actor`; refused while a save runs.
fn start(session: &Session, command: &str, actor: sw_api_types::ActorId) -> Reply<JobId> {
    let mut jobs = session.work.jobs();
    if jobs.list().any(|job| is_save(&job.path) && job.state == JobStateOwned::Running) {
        return Err(busy());
    }
    let Ok((job, _)) = jobs.start(command, actor, STORING.0) else {
        let max = u32::try_from(JOBS_MAX).expect("JOBS_MAX fits a u32");
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
    };
    Ok(job)
}

/// Ends `job` as `saved` says.
fn ended(session: &Session, job: JobId, saved: &Reply<()>) {
    let text = saved.as_ref().err().map(ToString::to_string);
    let end = match &text {
        None => Ended::Done,
        Some(error) => Ended::Failed(error),
    };
    session.work.jobs().end(job, end);
    session.note(ChangeKind::Jobs);
}

/// Notes that `job` is at `step`, and lets the task's other work go on.
async fn step(session: &Session, job: JobId, (phase, done): (&str, u16)) {
    session.work.jobs().progress(job, Permille::new(done), phase);
    session.note(ChangeKind::Jobs);
    futures_lite::future::yield_now().await;
}

async fn run(session: &Arc<Session>, (to, layout): (To, Option<&Layout>), (job, actor): (JobId, ActorId)) -> Reply<()> {
    match to {
        To::Same => same(session, (job, actor), layout).await,
        To::New(file) => new(session, (job, actor), (file, layout)).await,
    }
}

/// Gives the project of `session` `layout`, the arrangement of the window that shows it, to keep with the save. A
/// layout the project cannot keep leaves the one it had: the save goes on.
fn keep_layout(session: &Session, layout: Option<&Layout>) {
    let Some(layout) = layout else { return };
    if let Err(error) = session.tapes().set_project_layout(layout) {
        let why = error.to_string();
        logweaver_marks::warn!(name: "save.layout_unkept", "the project's layout is not kept: {why}", why: str = &why);
    }
}

/// Saves the project to its file: the tapes stored, what their runs and their store hold sealed. The runs go on.
/// A project kept as a folder of pieces is joined into one file once no recording runs; its finished unsaved results go
/// along, and those still computed are computed again there, as jobs of `actor`.
async fn same(session: &Arc<Session>, (job, actor): (JobId, ActorId), layout: Option<&Layout>) -> Reply<()> {
    {
        let project = locked(&session.project);
        let project = project.as_ref().ok_or_else(|| Error::unavailable(NO_FILES))?;
        if project.saved().is_none() {
            return Err(wrong_state("an untitled project is saved with session.project.save_as"));
        }
    }
    keep_layout(session, layout);
    let now = session.clock.now();
    sw_jobs::recipes::keep(&**session);
    let recipes = Recipes::of(&**session);
    let captures = session.change_tapes(|tapes| stored(tapes, now, &recipes))?;
    step(session, job, SEALING).await;
    captures.seal().map_err(|e| project::io("sealed", &e))?;
    if joining::is_folder(&captures) && session.tapes().recording().is_none() {
        step(session, job, JOINING).await;
        joining::join(session, &captures)?;
        sw_jobs::recipes::resume((session, actor));
    }
    project::moved(session);
    Ok(())
}

/// Saves the project to the new project file `file` and goes on in it. A copy of a project on disk takes its finished
/// unsaved results along; those still computed are computed again in the copy, as jobs of `actor` (TL-230).
async fn new(session: &Arc<Session>, (job, actor): (JobId, ActorId), (file, layout): (PathBuf, Option<&Layout>)) -> Reply<()> {
    let app_session = {
        let project = locked(&session.project);
        project.as_ref().ok_or_else(|| Error::unavailable(NO_FILES))?.app_session()
    };
    let saved = Saved::new(file)?;
    if !project_file::is_free(saved.file()).map_err(|e| project::io("read", &e))? {
        return Err(CallError::Api(SessionError::Exists));
    }
    keep_layout(session, layout);
    let in_memory = session.tapes().captures().held().is_some();
    if in_memory {
        moved_to(session, job, saved.file()).await?;
    } else {
        copied_tapes(session, job, saved.file(), app_session).await?;
        sw_jobs::recipes::resume((session, actor));
    }
    if let Some(project) = locked(&session.project).as_mut() {
        project.settle(Some(saved), None);
    }
    project::moved(session);
    Ok(())
}

/// Stores the tapes of `session`, which lie in RAM or spilled, seals them, and moves them to a new project file `to`,
/// where they go on. The results to keep are saved there, the file their store now has; then their recipes are stored
/// and sealed again.
async fn moved_to(session: &Session, job: JobId, to: &Path) -> Reply<()> {
    let now = session.clock.now();
    let recipes = Recipes::of(session);
    let captures = session.change_tapes(|tapes| stored(tapes, now, &recipes))?;
    step(session, job, SEALING).await;
    captures.seal().map_err(|e| project::io("sealed", &e))?;
    step(session, job, MOVING).await;
    captures.spill(to).map_err(|e| project::copy_error(&e))?;
    if !sw_jobs::recipes::keep(session) {
        return Ok(());
    }
    Recipes::of(session).store(&captures).map_err(project::tape_error)?;
    captures.seal().map_err(|e| project::io("sealed", &e))
}

/// Closes the runs of `session`'s tapes on disk, stores and seals them, and goes on in a copy of their project at
/// `to`.
async fn copied_tapes(session: &Session, job: JobId, to: &Path, app_session: u64) -> Reply<()> {
    let now = session.clock.now();
    let recipes = Recipes::of(session);
    let captures = session.change_tapes(|tapes| closed(tapes, now, &recipes))?;
    step(session, job, SEALING).await;
    captures.seal().map_err(|e| project::io("sealed", &e))?;
    let captures = joined(session, job, captures).await?;
    step(session, job, COPYING).await;
    let mut copy = project::copied(&captures, to, app_session)?;
    step(session, job, OPENING).await;
    let recipes = Recipes::of(session);
    let memory_max = session.memory_max();
    let mut tapes = session.tapes();
    if tapes.unstored() || tapes.recording().is_some() {
        // Written to during the copy: the copy misses it.
        drop(copy);
        copy = copied_again(&mut tapes, (session.clock.now(), &recipes), to, app_session)?;
    }
    let mut copied = Tapes::stored(copy, session.record).map_err(project::tape_error)?;
    let left = tapes.captures().clone();
    sw_jobs::adopt_unsaved(copied.captures(), left.store().take_unsaved(), memory_max);
    copied.go_on_from(&mut tapes);
    *tapes = copied;
    session.swapped(&tapes);
    drop(tapes);
    session.leave(&left);
    Ok(())
}

/// Removes the copy at `to`, closes the runs of `tapes` at `now`, stores them and `recipes`, seals them and copies
/// their project to `to` again.
fn copied_again(tapes: &mut Tapes, (now, recipes): (SessionTime, &Recipes), to: &Path, app_session: u64) -> Reply<Captures> {
    project::discard(to);
    let captures = closed(tapes, now, recipes)?;
    captures.seal().map_err(|e| project::io("sealed", &e))?;
    project::copied(&captures, to, app_session)
}

/// `captures`, the session's tapes', joined into one project file when they write a folder of pieces: the store the
/// session goes on in.
async fn joined(session: &Session, job: JobId, captures: Captures) -> Reply<Captures> {
    if !joining::is_folder(&captures) {
        return Ok(captures);
    }
    step(session, job, JOINING).await;
    joining::join(session, &captures)?;
    Ok(session.tapes().captures().clone())
}

/// Closes the runs of `tapes` at `now`, then stores them and `recipes` as [stored] does.
fn closed(tapes: &mut Tapes, now: SessionTime, recipes: &Recipes) -> Reply<Captures> {
    tapes.close_runs(now).map_err(project::tape_error)?;
    stored(tapes, now, recipes)
}

/// Stores `tapes` and the `recipes` of the session's derived tracks, seals what the runs hold, and gives their store to
/// seal. Without a recording their runs close at `now`, so the next act opens a new bench run; a recording goes on.
fn stored(tapes: &mut Tapes, now: SessionTime, recipes: &Recipes) -> Reply<Captures> {
    if tapes.recording().is_none() {
        // a script goes on filling its tracks over a save (SCR-1)
        tapes.close_unfilled_runs(now).map_err(project::tape_error)?;
    }
    tapes.store().map_err(project::tape_error)?;
    recipes.store(tapes.captures()).map_err(project::tape_error)?;
    tapes.seal_runs().map_err(project::tape_error)?;
    Ok(tapes.captures().clone())
}
