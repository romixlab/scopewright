//! What says when a sound file was made (FILE-4). The reader of the file finds the time in its header; the file system knows
//! when the file was last modified.
//!
//! Each may be wrong: a tag is written by hand or by a tool without a zone, and a copy changes a file's modification
//! time. A caller shows where the time came from.
//!
//! Zero is not a time: a time before [DATED_FROM](sw_items::tape::DATED_FROM) is the zero of a clock nobody set, and says nothing of when the file
//! was made, so it counts as no date.

use std::path::Path;
use std::time::UNIX_EPOCH;
use sw_items::tape::is_date;
use ww_si::Nanos;

/// What says when a sound file was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MadeSource {
    /// A Broadcast WAV's `bext` origination date and time.
    Bext,
    /// A WAV's `LIST` `INFO` creation date (`ICRD`), at midnight where it holds no time.
    ListInfo,
    /// A FLAC file's `DATE` tag, at midnight where it holds no time.
    FlacTag,
    /// The time the file was last modified: a copy sets it anew.
    Modified,
}

/// The time the file at `path` was last modified, UTC since the Unix epoch, which a copy sets anew. One before
/// [DATED_FROM](sw_items::tape::DATED_FROM) counts as none (FILE-13). Nothing of the file is read.
pub fn modified(path: &Path) -> Option<Nanos<i64>> {
    let since = std::fs::metadata(path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(Nanos::new(i64::try_from(since.as_nanos()).ok()?)).filter(is_date)
}
