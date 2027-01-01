//! The jobs that move a project's store or write its file again: one alone runs in a session, to its end.

use crate::state::Session;
use sw_session_api::{JobId, JobStateOwned, SessionError};
use sw_session_host::calls::wrong_state;
use wire_weaver::call::CallError;

/// The job of `session.project.save`.
pub(crate) const SAVE: &str = "session.project.save";

/// The job of `session.project.save_as`.
pub(crate) const SAVE_AS: &str = "session.project.save_as";

/// Whether a save of `session` runs, or a deletion of files, which saves too.
pub(crate) fn runs(session: &Session) -> bool {
    session.work.jobs().list().any(|job| runs_alone(&job.path) && job.state == JobStateOwned::Running)
}

/// Whether job `id` of `session` is one that [runs] to its end.
pub(crate) fn uncancellable(session: &Session, id: JobId) -> bool {
    let jobs = session.work.jobs();
    jobs.get(id).is_some_and(|job| runs_alone(&job.path) && job.state == JobStateOwned::Running)
}

/// The refusal of a call that waits for the save that runs.
pub(crate) fn busy() -> CallError<SessionError> {
    wrong_state("a save runs: wait for it to end")
}

/// Whether the job of the command `path` runs alone: it moves the session's store or writes its file again.
pub(crate) fn runs_alone(path: &str) -> bool {
    [SAVE, SAVE_AS, crate::reaching::FREEING].contains(&path)
}
