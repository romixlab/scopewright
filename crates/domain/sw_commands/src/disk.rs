//! The space left on the disk a session's data goes to (REC-1), asked of the file system on a thread that may wait.

use crate::project::NO_FILES;
use crate::state::Session;
use std::io::{Error as IoError, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use sw_api_types::SessionTime;
use sw_data_commands::Drives;
use sw_session_api::{DISK_WHY_MAX, DiskLeftOwned, SessionError};
use sw_session_host::calls::cut;
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::units::Byte;
use ww_si::{Bytes, Count, Nanos};

type Reply<T> = Result<T, CallError<SessionError>>;

/// The name of the question to the file system, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const DISK_TASK: &str = "sw-disk-left";

/// How long an answer stands before the file system is asked again.
const STANDS: Nanos<i64> = Nanos::new(5_000_000_000);

/// What tells the bytes free on the disk of a folder: the system, unless a test puts something in its place.
pub(crate) struct FreeSpace(Mutex<Drives>);

impl Default for FreeSpace {
    fn default() -> Self {
        Self(Mutex::new(Arc::new(available)))
    }
}

impl FreeSpace {
    /// The bytes free on the disk of `folder`.
    fn of(&self, folder: &Path) -> Result<u64, IoError> {
        let ask = Arc::clone(&*locked(&self.0));
        ask(folder)
    }
}

/// The space left on the disk of a session's data.
pub(crate) struct Disk {
    /// What tells it, one for the process.
    space: Arc<FreeSpace>,
    /// What the file system last told.
    last: Mutex<Option<Answered>>,
}

impl Disk {
    /// A disk nothing was told of yet, whose space `space` tells.
    pub(crate) fn new(space: Arc<FreeSpace>) -> Self {
        Self { space, last: Mutex::default() }
    }
}

/// What a file system answered.
struct Answered {
    /// The folder it is about; `None` for an answer a test gives, which is about any.
    folder: Option<PathBuf>,
    at: SessionTime,
    left: DiskLeftOwned,
}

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

#[cfg(feature = "test-support")]
impl crate::Commands {
    /// Has `free` tell the bytes free on the disk of every project, also of those opened later, in the place of the
    /// system, for a test. [`Self::answer_disk_left`] goes before it in the projects open then.
    pub fn use_disk(&self, free: impl Fn(&Path) -> Result<u64, IoError> + Send + Sync + 'static) {
        *locked(&self.process.free_space.0) = Arc::new(free);
    }

    /// Answers `free` for the space left on the disk of every open project from now on, whatever the disk of the test
    /// says; does nothing for a session in memory, which has no disk.
    pub fn answer_disk_left(&self, free: Count<Byte, u64>) {
        for session in self.process.sessions() {
            if folder(&session).is_some() {
                let (at, left) = (SessionTime::new(Nanos::new(i64::MAX)), DiskLeftOwned::Free { free });
                *locked(&session.disk.last) = Some(Answered { folder: None, at, left });
            }
        }
    }
}

/// The folder of the project file, or the untitled folder while there is none; `None` for a session in memory.
fn folder(session: &Session) -> Option<PathBuf> {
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

/// The bytes free to this user on the file system of `folder`. A folder not made yet will lie on the one of its
/// nearest parent that is there.
pub(crate) fn available(folder: &Path) -> Result<u64, IoError> {
    nearest(folder, |at| fs4::available_space(at))
}

/// What `ask` answers for `folder`, or for its nearest parent that is there.
fn nearest(folder: &Path, ask: impl Fn(&Path) -> Result<u64, IoError>) -> Result<u64, IoError> {
    let mut missing = None;
    for at in folder.ancestors() {
        match ask(at) {
            Err(error) if error.kind() == ErrorKind::NotFound => missing = Some(error),
            answer => return answer,
        }
    }
    Err(missing.unwrap_or_else(|| ErrorKind::NotFound.into()))
}

/// `answer` as the API tells it: an error of the system is an answer too, never 0 bytes.
fn told(answer: Result<u64, IoError>) -> DiskLeftOwned {
    match answer {
        Ok(free) => DiskLeftOwned::Free { free: Count::<Byte, u64>::new(free) },
        Err(error) => {
            let why = MaxLen::new(cut(&error.to_string(), DISK_WHY_MAX).to_owned()).expect("cut to DISK_WHY_MAX");
            DiskLeftOwned::Unread { why }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{available, nearest, told};
    use std::io::{Error as IoError, ErrorKind};
    use std::path::Path;
    use sw_session_api::DiskLeftOwned;

    #[test]
    fn a_folder_not_made_yet_counts_as_its_parent() {
        let ask = |at: &Path| match at.to_str() {
            Some("/disk/project") => Ok(7),
            Some("/disk" | "/") => Ok(1),
            _ => Err(ErrorKind::NotFound.into()),
        };
        let left = nearest(Path::new("/disk/project/untitled/deeper"), ask);
        assert_eq!(left.expect("the project's folder is there"), 7);
        let refused = nearest(Path::new("/disk/project"), |_| Err(ErrorKind::PermissionDenied.into()));
        assert_eq!(refused.expect_err("no parent is asked").kind(), ErrorKind::PermissionDenied);
    }

    #[test]
    fn the_system_answers_for_a_folder_not_made_yet() {
        let root = tempfile::tempdir().expect("a scratch folder");
        available(&root.path().join("untitled/deeper")).expect("the scratch folder's disk answers");
    }

    #[test]
    fn an_error_of_the_system_is_told_as_its_reason() {
        let DiskLeftOwned::Unread { why } = told(Err(IoError::other("the disk is gone"))) else {
            panic!("an error told as free space");
        };
        assert_eq!(why.as_str(), "the disk is gone");
    }
}
