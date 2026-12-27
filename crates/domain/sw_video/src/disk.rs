//! The room on the disk of a film: when the person is asked, and when the film must end.

use crate::limits::FREE_MIN;
use std::path::Path;
use ww_si::Bytes;

/// The disk films are written to.
pub trait Disk: Send + Sync {
    /// The bytes free on the drive of `folder`; `None` where the system does not say.
    fn free(&self, folder: &Path) -> Option<Bytes<u64>>;
}

/// The disk of this PC.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemDisk;

#[cfg(not(target_arch = "wasm32"))]
impl Disk for SystemDisk {
    /// A folder not made yet will lie on the drive of its nearest parent that is there.
    fn free(&self, folder: &Path) -> Option<Bytes<u64>> {
        let is_missing = |error: &std::io::Error| error.kind() == std::io::ErrorKind::NotFound;
        let mut answers = folder.ancestors().map(|at| fs4::available_space(at));
        let answer = answers.find(|answer| !answer.as_ref().is_err_and(is_missing))?;
        answer.ok().map(Bytes::new)
    }
}

/// What a film does about the room left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    /// Goes on.
    Enough,
    /// Goes on, and the person is asked whether it may.
    Ask,
    /// Ends and is kept.
    Full,
}

/// Watches the disk for one film: the person is asked once.
#[derive(Debug, Clone, Copy)]
pub struct DiskWatch {
    keep: Bytes<u64>,
    is_asked: bool,
}

impl DiskWatch {
    /// Of a film that is to leave `keep` free, the setting `data.keep_free`.
    pub fn new(keep: Bytes<u64>) -> Self {
        Self { keep, is_asked: false }
    }

    /// What to do with `free` bytes left. A disk that does not say counts as one with room.
    pub fn look(&mut self, free: Option<Bytes<u64>>) -> Room {
        let Some(free) = free else { return Room::Enough };
        if free <= FREE_MIN {
            return Room::Full;
        }
        if free >= self.keep || self.is_asked {
            return Room::Enough;
        }
        self.is_asked = true;
        Room::Ask
    }
}

#[cfg(test)]
mod tests {
    use super::{Disk as _, DiskWatch, Room, SystemDisk};
    use crate::limits::FREE_MIN;
    use ww_si::Bytes;

    #[test]
    fn the_person_is_asked_once_and_the_last_room_is_never_taken() {
        let mut watch = DiskWatch::new(Bytes::new(10 << 30));
        let gib = |n: u64| Some(Bytes::new(n << 30));
        assert_eq!(watch.look(gib(10)), Room::Enough);
        assert_eq!(watch.look(gib(9)), Room::Ask);
        assert_eq!(watch.look(gib(8)), Room::Enough, "asked already");
        assert_eq!(watch.look(None), Room::Enough);
        assert_eq!(watch.look(Some(FREE_MIN)), Room::Full);
    }

    #[test]
    fn a_folder_that_is_not_made_yet_has_the_room_of_its_parent() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let folder = scratch.path().join("videos/agents");
        assert!(SystemDisk.free(&folder).is_some());
        assert!(!folder.exists(), "to ask makes nothing");
    }
}
