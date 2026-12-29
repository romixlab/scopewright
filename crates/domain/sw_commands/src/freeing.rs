//! `session.project.off_timeline` and `session.project.delete_off_timeline` (FILE-24): the files taken off the timeline
//! whose bytes the project still holds, told by name and size, and deleted for good.
//!
//! The deletion runs as a job alone, as a save does ([crate::saving]): it saves the project, so that nothing not saved
//! names a deleted file, then has the store write the project file again without them ([Captures::remove_runs]). That runs
//! with no lock of the session held, so the window reads on.

use crate::disk;
use crate::project::{self, NO_FILES};
use crate::saving;
use crate::state::Session;
use crate::working::Fixed;
use std::sync::Arc;
use sw_api_types::RunId;
use sw_capture::{Captures, RemoveError, project_file};
use sw_session::{OffFile, Tapes};
use sw_session_api::{
    ChangeKind, Freed, JobId, JobStateOwned, OFF_FILES_MAX, OFF_NAME_MAX, OFF_WHY_MAX, OffFileOwned, OffTimelineOwned, SessionError,
};
use sw_session_host::calls::{connection, cut, wrong_state};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count};

/// The job of `session.project.delete_off_timeline`.
pub(crate) const DELETE: &str = "session.project.delete_off_timeline";
/// The task that adds up what the files take.
const WEIGH_TASK: &str = "sw-off-timeline";
/// The step of the job that writes the project file again, and how far it is into the job.
const DELETING: (&str, u16) = ("writing the project without the files", 500);

/// Why nothing is deleted from a project whose timeline shows every file it holds.
const NOTHING: &str = "no file was taken off the timeline";
/// Why a project saved from RAM keeps its files until it is opened again.
const REOPEN_FIRST: &str = "close the project and open it again first";

type Reply<T> = Result<T, CallError<SessionError>>;

/// The files off the timeline of `session`, what they take, and why they cannot be deleted now.
pub(crate) async fn found(session: &Arc<Session>) -> Reply<OffTimelineOwned> {
    if locked(&session.project).is_none() {
        return Err(Error::unavailable(NO_FILES).into());
    }
    let asked = Arc::clone(session);
    let weigh = move || {
        let (files, captures) = files_of(&asked.tapes());
        let refused = refusal(&asked, None).or_else(|| files.is_empty().then(|| NOTHING.to_owned()));
        (weighed(&captures, files), refused)
    };
    let (files, refused) = sw_session_host::host::blocking(&*session.tasks, WEIGH_TASK, weigh).await?;
    let files = files?;
    let bytes = files.iter().fold(0_u64, |all, (_, bytes)| all.saturating_add(bytes.get()));
    let count = Count::new(u32::try_from(files.len()).unwrap_or(u32::MAX));
    let files = files.into_iter().take(OFF_FILES_MAX).map(|(file, bytes)| OffFileOwned {
        name: file.file.and_then(|name| MaxLen::new(cut(&name, OFF_NAME_MAX).to_owned()).ok()),
        bytes: Count::new(bytes.get()),
        comes_back: file.comes_back,
    });
    Ok(OffTimelineOwned {
        files: MaxLen::new(files.collect()).expect("cut to OFF_FILES_MAX"),
        count,
        bytes: Count::new(bytes),
        refused: refused.map(|why| MaxLen::new(cut(&why, OFF_WHY_MAX).to_owned()).expect("cut to OFF_WHY_MAX")),
    })
}

/// Deletes the files off the timeline of the session `of` as a job of the caller of `cx`, and tells what that freed.
pub(crate) async fn delete(of: &Fixed, cx: &CallContext) -> Reply<Freed> {
    let session = &of.1;
    let me = session.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    if let Some(why) = refusal(session, None) {
        return Err(wrong_state(&why));
    }
    if session.tapes().off_files().is_empty() {
        return Err(wrong_state(NOTHING));
    }
    saving::run_alone(of, (DELETE, me.id), move |session, job| async move {
        saving::same(&session, (job, me.id), None).await?;
        saving::step(&session, job, DELETING).await;
        let freed = deleted(&session, job)?;
        session.note(ChangeKind::Storage);
        Ok(freed)
    })
    .await
}

/// Deletes the files of `session`, which was just saved, in its job `job`.
fn deleted(session: &Session, job: JobId) -> Reply<Freed> {
    // anything may have begun during the save
    if let Some(why) = refusal(session, Some(job)) {
        return Err(wrong_state(&why));
    }
    let (files, captures) = files_of(&session.tapes());
    let runs: Vec<RunId> = files.iter().map(|file| file.run).collect();
    if runs.is_empty() {
        return Ok(Freed { files: Count::new(0), bytes: Count::new(0) });
    }
    let bytes = captures.remove_runs(&runs).map_err(|error| refused(&error))?;
    // the files are gone: what fails from here on is put again by the next save
    session.change_tapes(|tapes| tapes.forget_off(&runs)).map_err(project::tape_error)?;
    captures.seal().map_err(|e| project::io("sealed", &e))?;
    Ok(Freed {
        files: Count::new(u32::try_from(runs.len()).unwrap_or(u32::MAX)),
        bytes: Count::new(bytes.get()),
    })
}

/// The files off the timeline of `tapes`, and the store that holds them.
fn files_of(tapes: &Tapes) -> (Vec<OffFile>, Captures) {
    (tapes.off_files(), tapes.captures().clone())
}

/// `files`, the largest first, each with the bytes it takes in `captures`.
fn weighed(captures: &Captures, files: Vec<OffFile>) -> Reply<Vec<(OffFile, Bytes<u64>)>> {
    let weigh = |file: OffFile| captures.run_bytes(file.run).map(|bytes| (file, bytes));
    let weighed: Result<Vec<_>, _> = files.into_iter().map(weigh).collect();
    let mut weighed = weighed.map_err(|e| project::io("measured", &e))?;
    weighed.sort_by_key(|(_, bytes)| core::cmp::Reverse(bytes.get()));
    Ok(weighed)
}

/// Why no file of `session` can be deleted now, in the words a person reads; `own` is the job that asks.
fn refusal(session: &Session, own: Option<JobId>) -> Option<String> {
    let file = {
        let project = locked(&session.project);
        let project = project.as_ref()?;
        if project.read_only() {
            return Some("the project is open read-only".to_owned());
        }
        project.saved().map(|saved| saved.file().to_path_buf())
    };
    let Some(file) = file else {
        return Some("the project has no file yet: save it first".to_owned());
    };
    {
        let tapes = session.tapes();
        // saved from RAM in this session: the store does not write its file again
        if tapes.captures().spilled_to().is_some() {
            return Some(REOPEN_FIRST.to_owned());
        }
        if tapes.recording().is_some() {
            return Some("a recording runs: stop it first".to_owned());
        }
        if tapes.imports() {
            return Some("a file is being imported: wait for it to end".to_owned());
        }
        if !tapes.fillers().is_empty() {
            return Some("a script or an agent still fills a track".to_owned());
        }
    }
    let other = |job: &sw_session_api::JobInfoOwned| job.state == JobStateOwned::Running && Some(job.id) != own;
    if session.work.jobs().list().any(other) {
        return Some("a job runs: wait for it to end or cancel it".to_owned());
    }
    // the new file lies beside the old one until it takes its place
    let needs = project_file::bytes(&file);
    let free = disk::beside(session)?.get();
    (free < needs).then(|| format!("the disk has {} free, this needs {}", sized(free), sized(needs)))
}

/// `bytes` for a person, as the window writes sizes.
fn sized(bytes: u64) -> String {
    const UNITS: [(&str, u64); 3] = [("GiB", 1 << 30), ("MiB", 1 << 20), ("KiB", 1 << 10)];
    let unit = UNITS.iter().find(|(_, unit)| bytes >= *unit);
    unit.map_or_else(
        || format!("{bytes} B"),
        |(name, unit)| format!("{}.{} {name}", bytes / unit, bytes % unit * 10 / unit),
    )
}

/// `error` as the answer of the command.
fn refused(error: &RemoveError) -> CallError<SessionError> {
    match error {
        RemoveError::Other(_) => wrong_state("undone tracks would go too: close and open the project first"),
        RemoveError::Held(_) => wrong_state("a file to delete is still read: try again in a moment"),
        RemoveError::Written(_) => wrong_state("a recording, a table or a script writes the project"),
        RemoveError::Store(error) => match (project::copy_error(error), core::error::Error::source(error)) {
            // the store says what is wrong with the project
            (CallError::Common(_), Some(cause)) => Error::internal(format!("nothing was deleted: {cause:?}")).into(),
            (answer, _) => answer,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::sized;

    #[test]
    fn sizes_are_told_in_the_unit_that_fits() {
        let told = [0, 1_023, 1_536, 20 << 20, 3 << 30].map(sized);
        assert_eq!(told, ["0 B", "1023 B", "1.5 KiB", "20.0 MiB", "3.0 GiB"]);
    }
}
