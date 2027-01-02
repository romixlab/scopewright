//! The space left on the disks of the projects, as a test sets it (REC-1).

use crate::disk::Answered;
use crate::disk_left::folder;
use std::io::Error as IoError;
use std::path::Path;
use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_session_api::DiskLeftOwned;
use sw_session_host::lock::locked;
use ww_si::units::Byte;
use ww_si::{Count, Nanos};

impl crate::commands::Commands {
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
