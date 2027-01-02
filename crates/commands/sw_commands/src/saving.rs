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
//! ([crate::joining]): at a save once no recording runs, and before a copy. At such a save a store that moved from memory to the
//! project's file is opened from there too, as only then a keep rule works in it ([joining::opened_in_place]).

use crate::finishing;
use crate::joining;
use crate::project::{self, NO_FILES, Saved};
use crate::spilling::Claim;
use crate::state;
use crate::state::Session;
use crate::store_jobs::SAVE;
use crate::store_jobs::SAVE_AS;
use crate::store_jobs::busy;
use crate::store_jobs::runs_alone;
use crate::storing::{keep_layout, stored};
use crate::working::{Fixed, PROJECT_CLOSED, denied};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_actors::Access;
use sw_api_types::{ActorId, LimitError, SessionTime};
use sw_capture::Captures;
use sw_jobs::recipes::Recipes;
use sw_jobs::{Ended, Host as _};
use sw_layouts::Layout;
use sw_session::Tapes;
use sw_session_api::{ChangeKind, JOBS_MAX, JobId, JobStateOwned, SessionError};
use sw_session_host::calls::{connection, wrong_state};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_si::Permille;

/// The task a save runs on.
pub const TASK: &str = "sw-save";

/// The steps of a save, as its job shows them, and how far each is into it.
const STORING: (&str, u16) = ("storing the tapes", 0);
const SEALING: (&str, u16) = ("sealing the project", 200);
const WRITING: (&str, u16) = ("writing what was in RAM only", 250);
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
/// refused before the job starts. Refused too once the project `of` closed: its session holds another one then.
pub(crate) async fn save(of: &Fixed, cx: &CallContext, (path, layout): (Option<&str>, Option<Layout>)) -> Reply<()> {
    let (_, session) = of;
    let me = session.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let (command, to) = match path {
        None => (SAVE, To::Same),
        Some(path) => (SAVE_AS, To::New(file_for(session, cx, path)?)),
    };
    run_alone(of, (command, me.id), move |task, job| async move {
        run(&task, (to, layout.as_ref()), (job, me.id)).await
    })
    .await
}

/// Runs `work` on a task of its own as the job `command` of `actor`, while no other work of this kind and no spill runs on
/// the session: a save, or the deletion of files ([crate::freeing]). Answers once it ends. Refused once the project `of`
/// closed: its session holds another one then.
pub(crate) async fn run_alone<T, W>(
    (key, session): &Fixed,
    (command, actor): (&str, ActorId),
    work: impl FnOnce(Arc<Session>, JobId) -> W + Send + 'static,
) -> Reply<T>
where
    T: Send + 'static,
    W: Future<Output = Reply<T>> + Send + 'static,
{
    let job = start(session, command, actor)?;
    // From here on no close begins, as the job runs.
    if session.key() != *key {
        session.work.jobs().end(job, Ended::Failed(PROJECT_CLOSED));
        session.note(ChangeKind::Jobs);
        return Err(denied(PROJECT_CLOSED).into());
    }
    let (answer, answered) = futures_channel::oneshot::channel();
    let task = Arc::clone(session);
    // one runs at a time, so it is free here
    let claim = Claim::new(session, |session| &session.moves.save);
    let whole = Box::pin(async move {
        let done = match task.moves.spill.ended().await {
            Ok(()) => work(Arc::clone(&task), job).await,
            Err(error) => Err(error),
        };
        // before the job ends, which lets the next one start
        drop(claim);
        ended(&task, job, &done);
        // A caller gone meanwhile finds the end in the job.
        answer.send(done).ok();
    });
    if let Err(error) = session.tasks.spawn(TASK, whole) {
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

/// Starts the job of `command` for `actor`; refused while a save runs.
fn start(session: &Session, command: &str, actor: sw_api_types::ActorId) -> Reply<JobId> {
    let mut jobs = session.work.jobs();
    if jobs.list().any(|job| runs_alone(&job.path) && job.state == JobStateOwned::Running) {
        return Err(busy());
    }
    let Ok((job, _)) = jobs.start(command, actor, STORING.0) else {
        let max = u32::try_from(JOBS_MAX).expect("JOBS_MAX fits a u32");
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
    };
    Ok(job)
}

/// Ends `job` as `saved` says.
fn ended<T>(session: &Session, job: JobId, saved: &Reply<T>) {
    let text = saved.as_ref().err().map(ToString::to_string);
    let end = match &text {
        None => Ended::Done,
        Some(error) => Ended::Failed(error),
    };
    session.work.jobs().end(job, end);
    session.note(ChangeKind::Jobs);
}

/// Notes that `job` is at `step`, and lets the task's other work go on.
pub(crate) async fn step(session: &Session, job: JobId, (phase, done): (&str, u16)) {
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

/// Saves the project to its file: the tapes stored, what their runs and their store hold sealed. The runs go on.
/// A project kept as a folder of pieces is joined into one file once no recording runs; its finished unsaved results go
/// along, and those still computed are computed again there, as jobs of `actor`.
pub(crate) async fn same(session: &Arc<Session>, (job, actor): (JobId, ActorId), layout: Option<&Layout>) -> Reply<()> {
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
    written(session, job, &captures).await?;
    if joining::is_folder(&captures) && session.tapes().recording().is_none() {
        step(session, job, JOINING).await;
        joining::join(session, &captures)?;
        sw_jobs::recipes::resume((session, actor));
    }
    let again = joining::opened_in_place(session, (job, actor));
    state::moved(session);
    again
}

/// Saves the project to the new project file `file` and goes on in it. A copy of a project on disk takes its finished
/// unsaved results along; those still computed are computed again in the copy, as jobs of `actor` (TL-230).
async fn new(session: &Arc<Session>, (job, actor): (JobId, ActorId), (file, layout): (PathBuf, Option<&Layout>)) -> Reply<()> {
    let app_session = {
        let project = locked(&session.project);
        project.as_ref().ok_or_else(|| Error::unavailable(NO_FILES))?.app_session()
    };
    let saved = Saved::new(file)?;
    if !sw_project_file::is_free(saved.file()).map_err(|e| project::io("read", &e))? {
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
    let again = joining::opened_in_place(session, (job, actor));
    state::moved(session);
    again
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
    sw_data_commands::end_all(session);
    let captures = session.change_tapes(|tapes| closed(tapes, now, &recipes))?;
    step(session, job, SEALING).await;
    captures.seal().map_err(|e| project::io("sealed", &e))?;
    written(session, job, &captures).await?;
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
        sw_data_commands::end_all(session);
        copy = copied_again((session, &mut tapes), &recipes, to, app_session)?;
    }
    let mut copied = Tapes::stored(copy, session.record).map_err(project::tape_error)?;
    let left = tapes.captures().clone();
    sw_jobs::adopt_unsaved(copied.captures(), left.store().take_unsaved(), memory_max);
    copied.go_on_from(&mut tapes);
    // an import under way writes into the project that is left: what of it was copied belongs to nothing
    copied.take_back_left_over();
    *tapes = copied;
    session.swapped(&tapes);
    drop(tapes);
    session.leave(&left);
    Ok(())
}

/// Removes the copy at `to`, closes the runs of `tapes`, those of `session`, stores them and `recipes`, seals them and copies
/// their project to `to` again.
fn copied_again((session, tapes): (&Session, &mut Tapes), recipes: &Recipes, to: &Path, app_session: u64) -> Reply<Captures> {
    project::discard(to);
    let captures = closed(tapes, session.clock.now(), recipes)?;
    captures.seal().map_err(|e| project::io("sealed", &e))?;
    captures.finish().map_err(|error| finishing::refused(session, &captures, &error))?;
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

/// Writes what the ended runs of `captures` hold in RAM only (REC-27). The tapes are stored and sealed by then, so a disk
/// without room for this fails a save that kept all the rest.
async fn written(session: &Session, job: JobId, captures: &Captures) -> Reply<()> {
    if captures.unwritten().is_some() {
        step(session, job, WRITING).await;
    }
    finishing::finish(session, captures).await
}

/// Closes the runs of `tapes` at `now`, then stores them and `recipes` as [stored] does.
fn closed(tapes: &mut Tapes, now: SessionTime, recipes: &Recipes) -> Reply<Captures> {
    tapes.close_runs(now).map_err(project::tape_error)?;
    stored(tapes, now, recipes)
}
