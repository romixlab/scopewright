//! The space left on the disk a session's data goes to (REC-1): what [crate::disk] answers, for the session's folder.

use crate::disk::Answered;
use crate::disk::DISK_TASK;
use crate::disk::STANDS;
use crate::disk::told;
use crate::project::NO_FILES;
use crate::state::Session;
use std::path::{Path, PathBuf};
use sw_api_types::SessionTime;
use sw_session_api::{DiskLeftOwned, SessionError};
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};
use ww_si::Bytes;

type Reply<T> = Result<T, CallError<SessionError>>;

/// The space left on the disk `session`'s data goes to: the answer of the last seconds, or a new one.
pub(crate) async fn left(session: &Session) -> Reply<DiskLeftOwned> {
    let folder = folder(session).ok_or_else(|| Error::unavailable(NO_FILES))?;
    let now = session.clock.now();
    if let Some(known) = standing(session, &folder, now) {
        return Ok(known);
    }
    let (asked, free_space) = (folder.clone(), session.disk.space.clone());
    let answer = sw_session_host::host::blocking(&*session.tasks, DISK_TASK, move || free_space.of(&asked)).await?;
    let left = told(answer);
    *locked(&session.disk.last) = Some(Answered { folder: Some(folder), at: now, left: left.clone() });
    Ok(left)
}

/// The bytes free on the disk that `session` writes to, asked anew, for which it waits: a fast writer fills a disk within
/// seconds. `None` where the system does not say, and for data in memory, which takes no disk.
pub(crate) fn free(session: &Session) -> Option<Bytes<u64>> {
    let captures = session.tapes().captures().clone();
    if captures.held().is_some() && !crate::limits::on_disk(&captures) {
        return None;
    }
    beside(session)
}

/// The bytes free on the disk that a file of `session` would be written to, also while its data is in memory. `None` where
/// the system does not say, and for a session without a disk.
pub(crate) fn beside(session: &Session) -> Option<Bytes<u64>> {
    let folder = folder(session)?;
    let now = session.clock.now();
    // an answer that a test gave is of no time yet to come
    let given = standing(session, &folder, now).filter(|_| locked(&session.disk.last).as_ref().is_some_and(|last| last.at > now));
    let left = given.unwrap_or_else(|| {
        let left = told(session.disk.space.of(&folder));
        *locked(&session.disk.last) = Some(Answered { folder: Some(folder), at: now, left: left.clone() });
        left
    });
    match left {
        DiskLeftOwned::Free { free } => Some(Bytes::new(free.get())),
        _ => None,
    }
}

/// The folder of the project file, or the untitled folder while there is none; `None` for a session in memory.
pub(crate) fn folder(session: &Session) -> Option<PathBuf> {
    let project = locked(&session.project);
    let project = project.as_ref()?;
    let saved = project.saved().and_then(|saved| saved.file().parent());
    Some(saved.map_or_else(|| project.folders().untitled(), Path::to_path_buf))
}

/// The last answer, while it is about `folder` and not older than [STANDS].
fn standing(session: &Session, folder: &Path, now: SessionTime) -> Option<DiskLeftOwned> {
    let last = locked(&session.disk.last);
    let last = last.as_ref().filter(|last| last.folder.as_deref().is_none_or(|of| of == folder))?;
    let age = now.raw().saturating_sub(last.at.raw());
    (age < STANDS.get()).then(|| last.left.clone())
}
