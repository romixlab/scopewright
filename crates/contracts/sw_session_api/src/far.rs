//! Files that stand far from everything else in a session (FILE-13).

use crate::{FileTime, MOVE_RUNS_MAX};
use sw_api_types::{RunId, SessionSpan, SessionTime};
use ww_api::prelude::*;

/// Most groups of files `far_files` lists, the earliest first.
pub const FAR_FILES_MAX: usize = 64;
/// Longest name of a file `far_files` gives, in bytes.
pub const FAR_NAME_MAX: usize = 255;

/// Files that stand together at least a day from the rest of the session, as a log of last month does beside a recording
/// of today (FILE-13). The rest is what was recorded, or, among files alone, the one opened first and those near it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FarFiles<'i> {
    /// Their runs as `session.tapes.move_runs` takes them, the earliest first.
    pub runs: MaxLen<RefVec<'i, RunId>, MOVE_RUNS_MAX>,
    /// The name of the earliest file; `None` where it is not known.
    pub name: Option<MaxLen<&'i str, FAR_NAME_MAX>>,
    /// Where the earliest starts.
    pub start: SessionTime,
    /// When the earliest says it was made; `None` for a file without a date.
    pub own_date: Option<FileTime>,
    /// How long the stretch without data is between them and the rest.
    pub away: SessionSpan,
    /// The `start` for `session.tapes.move_runs` that puts them near the rest: right after its last run, or at the start
    /// of the run that is still recorded.
    pub near: SessionTime,
}
