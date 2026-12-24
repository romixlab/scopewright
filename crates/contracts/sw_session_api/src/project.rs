//! `session.project`: the caller's session kept: saved, moved to disk, closed, and where its data lies.

use crate::{ProjectPath, SESSION_NAME_MAX, SessionError, Storage};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Byte;

/// The caller's session's project and where its data lies.
#[ww_trait(local = "Project")]
pub trait ProjectApi {
    /// Saves the session's project where it was opened or last saved. A recording goes on into it.
    #[effect(persist)]
    fn save() -> Result<(), SessionError>;

    /// Saves the session's project to a new file and goes on there; refuses a file that exists. A recording of a
    /// session kept in RAM or in the untitled folder goes on into it; one of a project opened from a file is refused
    /// for now (PLAT-25).
    #[effect(persist)]
    fn save_as(path: ProjectPath<'i>) -> Result<(), SessionError>;

    /// Names the session's project. An untitled one takes the name for its tab and title, and for its file once saved;
    /// a saved one is renamed on disk: its file takes the name in the same folder. Refused for a name that is empty,
    /// holds a path separator or starts with a dot, for one a file of that folder has, for a project another session or
    /// process has open, and for a read-only one or a comparison.
    #[effect(persist)]
    fn rename(name: MaxLen<&'i str, SESSION_NAME_MAX>) -> Result<(), SessionError>;

    /// A free path in the projects folder to save the session under: the first opened file's name, else the first
    /// device role, with the date (UTC). Unavailable without a disk.
    #[effect(read)]
    fn suggest_path() -> Result<ProjectPath<'i>, SessionError>;

    /// Moves the session's data from RAM to the untitled folder on disk now, as it does by itself past the settings
    /// `session.spill_bytes` or `session.spill_idle` once they are set; a recording goes on through it. A session that
    /// dropped data keeps its holes and drops no more. A session on disk already is left as it is. Unavailable without
    /// a disk.
    #[effect(persist)]
    fn spill() -> Result<(), SessionError>;

    /// Closes the session; refuses unsaved changes.
    #[effect(edit)]
    fn close() -> Result<(), SessionError>;

    /// Closes the session and drops its unsaved changes.
    #[effect(destructive)]
    fn discard_and_close() -> Result<(), SessionError>;

    /// Where the session's data lies and how much there is (PLAT-8).
    #[effect(read)]
    fn storage() -> Result<Storage<'i>, SessionError>;

    /// The space left on the disk the session's data goes to (REC-1): the file system of its project file, or of the
    /// untitled folder while it has none. An answer may be some seconds old. Unavailable without a disk.
    #[effect(read)]
    fn disk_left() -> Result<DiskLeft<'i>, SessionError>;
}

/// Longest reason the space left on a disk is not known, in bytes.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const DISK_WHY_MAX: usize = 256;

/// What the file system of a session's data told of its space.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum DiskLeft<'i> {
    /// It has this much left for the user the program runs as.
    Free {
        /// The bytes free.
        free: Count<Byte, u64>,
    },
    /// It did not tell.
    Unread {
        /// The system's error.
        why: MaxLen<&'i str, DISK_WHY_MAX>,
    },
}

#[cfg(feature = "local")]
pub use crate::local::{Project, ProjectDyn};
