//! `session.project.off_timeline` and `session.project.delete_off_timeline` (FILE-24): the files taken off the timeline
//! whose bytes the project still holds, told by name and size, and deleted for good.
//!
//! The deletion runs as a job alone, as a save does ([crate::saving]): it saves the project, so that nothing not saved
//! names a deleted file, then has the store write the project file again without them ([Captures::remove_runs]). That runs
//! with no lock of the session held, so the window reads on.

use crate::disk;
use crate::project::{self, NO_FILES};
use crate::reaching::FREEING;
use crate::saving;
use crate::state::Session;
use crate::working::Fixed;
use std::sync::Arc;
use sw_api_types::RunId;
use sw_capture::{Captures, RemoveError, project_file};
use sw_script::known::TextHash;
use sw_session::{OffFile, Tapes};
use sw_session_api::{
    ChangeKind, FREED_WHY_MAX, FreedOwned, JobId, JobStateOwned, OFF_FILES_MAX, OFF_NAME_MAX, OFF_WHY_MAX, OffFileOwned, OffListId,
    OffTimelineOwned, SessionError,
};
use sw_session_host::calls::{connection, cut, wrong_state};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count};

/// The task that adds up what the files take.
const WEIGH_TASK: &str = "sw-off-timeline";
/// The step of the job that writes the project file again, and how far it is into the job.
const DELETING: (&str, u16) = ("writing the project without the files", 500);

/// Why nothing is deleted from a project whose timeline shows every file it holds.
const NOTHING: &str = "no file was taken off the timeline";
/// Why nothing is deleted when the files are other ones than the caller saw.
const CHANGED: &str = "the files off the timeline changed: look again";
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
        let frees = refused.map_or_else(|| captures.freed_min(&runs_of(&files)).map_err(|error| told(&error)), Err);
        (list_id(&files), weighed(&captures, files), frees)
    };
    let (list, files, frees) = sw_session_host::host::blocking(&*session.tasks, WEIGH_TASK, weigh).await?;
    let files = files?;
    let bytes = files.iter().fold(0_u64, |all, (_, bytes)| all.saturating_add(bytes.get()));
    let (frees_min, refused) = match frees {
        Ok(bytes) => (Some(Count::new(bytes.get())), None),
        Err(why) => (None, Some(why)),
    };
    let count = Count::new(u32::try_from(files.len()).unwrap_or(u32::MAX));
    let files = files.into_iter().take(OFF_FILES_MAX).map(|(file, bytes)| OffFileOwned {
        name: file.file.and_then(|name| MaxLen::new(cut(&name, OFF_NAME_MAX).to_owned()).ok()),
        bytes: Count::new(bytes.get()),
        comes_back: file.comes_back,
    });
    Ok(OffTimelineOwned {
        list,
        files: MaxLen::new(files.collect()).expect("cut to OFF_FILES_MAX"),
        count,
        bytes: Count::new(bytes),
        frees_min,
        refused: refused.map(|why| MaxLen::new(cut(&why, OFF_WHY_MAX).to_owned()).expect("cut to OFF_WHY_MAX")),
    })
}

fn runs_of(files: &[OffFile]) -> Vec<RunId> {
    files.iter().map(|file| file.run).collect()
}

/// Names the list of `files`, in whatever order they stand.
fn list_id(files: &[OffFile]) -> OffListId {
    // every whole number up to here is a float of its own
    const FLOAT_BITS: u32 = 53;
    let mut lines: Vec<_> = files.iter().map(|file| (file.run, file.comes_back)).collect();
    lines.sort_unstable();
    let text: String = lines
        .iter()
        .map(|(run, back)| format!("{:032x} {:x} {back}\n", u128::from_be_bytes(run.record), run.nonce))
        .collect();
    OffListId(TextHash::of(&text).first() >> (u64::BITS - FLOAT_BITS))
}

/// The files off the timeline of `tapes`, and the store that holds them; refused unless they are those of the list `seen`.
fn as_seen(tapes: &Tapes, seen: OffListId) -> Reply<(Vec<OffFile>, Captures)> {
    let (files, captures) = files_of(tapes);
    if list_id(&files) == seen {
        Ok((files, captures))
    } else {
        Err(wrong_state(CHANGED))
    }
}

/// What a question asks about a deletion from `session` with `args`, after the name of who asks: the files by name, how many
/// and what they take. The command runs only on the list that its arguments name, so a yes counts for these files alone.
pub(crate) fn says(session: &Session, args: Option<&str>) -> String {
    let (files, captures) = files_of(&session.tapes());
    let seen = args.and_then(|args| serde_json::from_str::<serde_json::Value>(args).ok());
    let seen = seen.and_then(|args| args.get("seen")?.as_u64());
    if seen != Some(list_id(&files).0) {
        return "wants to delete files taken off the timeline, but looked at another list than there is now: nothing will be deleted"
            .to_owned();
    }
    let count = files.len();
    let (names, size) = match weighed(&captures, files) {
        Ok(files) => {
            let bytes = files.iter().fold(0_u64, |all, (_, bytes)| all.saturating_add(bytes.get()));
            (files.into_iter().map(|(file, _)| file.file).collect::<Vec<_>>(), sized(bytes))
        }
        Err(_) => (Vec::new(), "their size is not known".to_owned()),
    };
    let names: Vec<&str> = names.iter().flatten().map(String::as_str).collect();
    sw_actors::deletes_files((count, &size), &names)
}

/// Deletes the files off the timeline of the session `of` as a job of the caller of `cx`, if they are those of the list
/// `seen`, and tells what that freed.
pub(crate) async fn delete(of: &Fixed, cx: &CallContext, seen: OffListId) -> Reply<FreedOwned> {
    let session = &of.1;
    let me = session.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    if let Some(why) = refusal(session, None) {
        return Err(wrong_state(&why));
    }
    if as_seen(&session.tapes(), seen)?.0.is_empty() {
        return Err(wrong_state(NOTHING));
    }
    saving::run_alone(of, (FREEING, me.id), move |session, job| async move {
        saving::same(&session, (job, me.id), None).await?;
        saving::step(&session, job, DELETING).await;
        let freed = deleted(&session, job, seen)?;
        session.note(ChangeKind::Storage);
        Ok(freed)
    })
    .await
}

/// Deletes the files of the list `seen` from `session`, which was just saved, in its job `job`.
fn deleted(session: &Session, job: JobId, seen: OffListId) -> Reply<FreedOwned> {
    // anything may have begun during the save
    if let Some(why) = refusal(session, Some(job)) {
        return Err(wrong_state(&why));
    }
    let (files, captures) = as_seen(&session.tapes(), seen)?;
    let runs = runs_of(&files);
    let bytes = captures.remove_runs(&runs).map_err(|error| refused(&error))?;
    #[cfg(feature = "test-support")]
    if session.closes_after_freeing.load(core::sync::atomic::Ordering::Acquire) {
        captures.close().expect("a test closes the store");
    }
    // The files are gone: what fails from here on is no failure of the deletion, and the next save puts it again.
    let forgotten = session.change_tapes(|tapes| tapes.forget_off(&runs)).map_err(|e| causes(&e));
    let tidied = forgotten.and_then(|()| captures.seal().map_err(|e| causes(&e)));
    Ok(FreedOwned {
        files: Count::new(u32::try_from(runs.len()).unwrap_or(u32::MAX)),
        bytes: Count::new(bytes.get()),
        untidied: tidied
            .err()
            .map(|why| MaxLen::new(cut(&why, FREED_WHY_MAX).to_owned()).expect("cut to FREED_WHY_MAX")),
    })
}

/// `error` with what caused it, in one line.
fn causes(error: &dyn core::error::Error) -> String {
    let all = core::iter::successors(Some(error), |error| error.source());
    let mut told: Vec<String> = all.map(ToString::to_string).collect();
    told.dedup();
    told.join(": ")
}

#[cfg(feature = "test-support")]
impl crate::Commands {
    /// Closes the store of every open project as soon as a deletion took its files out, so that what comes after fails.
    pub fn close_after_freeing(&self) {
        for session in self.process.sessions() {
            session.closes_after_freeing.store(true, core::sync::atomic::Ordering::Release);
        }
    }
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

/// `error` in words; what the store says of it is in the log.
fn told(error: &RemoveError) -> String {
    if let RemoveError::State(cause) | RemoveError::Store(cause) = error {
        crate::marks::project_failed("written again", cause);
    }
    error.to_string()
}

/// `error` as the answer of the command.
fn refused(error: &RemoveError) -> CallError<SessionError> {
    match error {
        RemoveError::Store(cause) => project::copy_error(cause),
        _ => wrong_state(&told(error)),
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
