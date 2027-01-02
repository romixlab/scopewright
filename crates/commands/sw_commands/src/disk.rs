//! The space left on the disk a session's data goes to (REC-1), asked of the file system on a thread that may wait.

use std::io::{Error as IoError, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use sw_api_types::SessionTime;
use sw_data_commands::Drives;
use sw_session_api::{DISK_WHY_MAX, DiskLeftOwned};
use sw_session_host::calls::cut;
use sw_session_host::lock::locked;
use ww_api::prelude::MaxLen;
use ww_si::units::Byte;
use ww_si::{Count, Nanos};

/// The name of the question to the file system, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub(crate) const DISK_TASK: &str = "sw-disk-left";

/// How long an answer stands before the file system is asked again.
pub(crate) const STANDS: Nanos<i64> = Nanos::new(5_000_000_000);

/// What tells the bytes free on the disk of a folder: the system, unless a test puts something in its place.
pub(crate) struct FreeSpace(pub(crate) Mutex<Drives>);

impl Default for FreeSpace {
    fn default() -> Self {
        Self(Mutex::new(Arc::new(available)))
    }
}

impl FreeSpace {
    /// The bytes free on the disk of `folder`.
    pub(crate) fn of(&self, folder: &Path) -> Result<u64, IoError> {
        let ask = Arc::clone(&*locked(&self.0));
        ask(folder)
    }
}

/// The space left on the disk of a session's data.
pub(crate) struct Disk {
    /// What tells it, one for the process.
    pub(crate) space: Arc<FreeSpace>,
    /// What the file system last told.
    pub(crate) last: Mutex<Option<Answered>>,
}

impl Disk {
    /// A disk nothing was told of yet, whose space `space` tells.
    pub(crate) fn new(space: Arc<FreeSpace>) -> Self {
        Self { space, last: Mutex::default() }
    }
}

/// What a file system answered.
pub(crate) struct Answered {
    /// The folder it is about; `None` for an answer a test gives, which is about any.
    pub(crate) folder: Option<PathBuf>,
    pub(crate) at: SessionTime,
    pub(crate) left: DiskLeftOwned,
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
pub(crate) fn told(answer: Result<u64, IoError>) -> DiskLeftOwned {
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
