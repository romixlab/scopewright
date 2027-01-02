//! `session.project`: the caller's session kept: saved, moved to disk, closed, and where its data lies.

use crate::{ProjectPath, SESSION_NAME_MAX, SessionError, Storage};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::{Byte, Entry};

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

    /// A free path in the projects folder to save the session under, as `save_as` takes it from the caller: whole for a
    /// person, relative to that folder for an agent or a script. It has the first opened file's name, else the first
    /// device role, with the date (UTC). Unavailable without a disk.
    #[effect(read)]
    fn suggest_path() -> Result<ProjectPath<'i>, SessionError>;

    /// Moves the session's data from RAM to the untitled folder on disk now, as it does by itself past the settings
    /// `session.spill_bytes` or `session.spill_idle` once they are set; a recording goes on through it. A session that
    /// dropped data keeps its holes and drops no more. A session on disk already is left as it is. Unavailable without
    /// a disk.
    #[effect(persist)]
    fn spill() -> Result<(), SessionError>;

    /// Closes the session; refuses unsaved changes. What a keep rule holds in RAM is written first: a disk without room for it
    /// refuses the close with `DiskFull`, and the session stays open with its recording ended (REC-27).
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

    /// The files taken off the timeline whose bytes the project still holds (FILE-24): what `delete_off_timeline` would
    /// free, and why it cannot now. Nothing changes. Unavailable without a disk.
    #[effect(read)]
    fn off_timeline() -> Result<OffTimeline<'i>, SessionError>;

    /// Deletes the files that `off_timeline` lists for good and gives their space on the disk back (FILE-24): no undo or
    /// redo brings one back. Saves the project first, then writes its file again without them, which needs as much free
    /// space as the project takes. What the timeline shows stays as it is, and a crash leaves the project whole. Refused
    /// when the files are no longer those of `seen`, the `list` that `off_timeline` answered: look again then. Refused too
    /// for a project without a file or open read-only, while a recording, an import or another job runs, while a script
    /// fills a track, and with too little room on the disk.
    #[effect(destructive)]
    fn delete_off_timeline(seen: OffListId) -> Result<Freed<'i>, SessionError>;

    /// Loses what ended recordings hold in RAM only and the disk refuses, `unwritten` of `storage`, and tells how many bytes
    /// that were (REC-27). What fits is written first; the rest reads as a hole that says so. Refused when more is there than
    /// `seen`, the bytes the person was told of. Only the person does this.
    #[effect(destructive)]
    fn give_up_unwritten(seen: Count<Byte, u64>) -> Result<Count<Byte, u64>, SessionError>;
}

/// Most files [OffTimeline] names.
pub const OFF_FILES_MAX: usize = 256;

/// Longest reason why files off the timeline cannot be deleted now, in bytes.
pub const OFF_WHY_MAX: usize = 64;

/// Names one list of files off the timeline: another file, or one that an undo no longer brings back, gives another. Below
/// 2^53, so that a client which reads numbers as floats sends back the same.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct OffListId(pub u64);

/// The files taken off the timeline whose bytes the project still holds.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct OffTimeline<'i> {
    /// Names this list, those past `files` too, for the deletion of what it names.
    pub list: OffListId,
    /// The largest of them, that one first.
    pub files: MaxLen<RefVec<'i, OffFile<'i>>, OFF_FILES_MAX>,
    /// How many there are, those past `files` too.
    pub count: Count<Entry, u32>,
    /// The bytes their data takes in the project, all together.
    pub bytes: Count<Byte, u64>,
    /// The bytes the project gets smaller by at least when they are deleted; none while that is refused.
    pub frees_min: Option<Count<Byte, u64>>,
    /// Why they cannot be deleted now; none when they can.
    pub refused: Option<MaxLen<&'i str, OFF_WHY_MAX>>,
}

/// A file taken off the timeline.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct OffFile<'i> {
    /// Its name; none where the project does not know it any more.
    pub name: Option<MaxLen<&'i str, OFF_NAME_MAX>>,
    /// The bytes it takes in the project.
    pub bytes: Count<Byte, u64>,
    /// An undo or a redo may still bring it back; false for one dropped for good.
    pub comes_back: bool,
}

/// Longest name of a file off the timeline, in bytes; a longer one is cut.
pub const OFF_NAME_MAX: usize = 256;

/// Longest reason why the project could not be tidied after a deletion, in bytes; a longer one is cut.
pub const FREED_WHY_MAX: usize = 256;

/// What a deletion freed.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Freed<'i> {
    /// The files deleted.
    pub files: Count<Entry, u32>,
    /// The bytes the project got smaller by on the disk.
    pub bytes: Count<Byte, u64>,
    /// What failed once the files were gone: the project may still list them until its next save. None when all went well.
    pub untidied: Option<MaxLen<&'i str, FREED_WHY_MAX>>,
}

/// Longest reason the space left on a disk is not known, in bytes.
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
