//! One tape of a project: a named group of runs, as a user item of the project, so a saved project lists its tapes
//! as the session that wrote them did.
//!
//! The item is about the whole project, without anchors; one item per tape, put again when the tape changes, and
//! deleted when the tape is removed. The payload is a [Tape] in shrink_wrap bytes.
//!
//! Up to `w1.3` a tape was one run: `run`, `kind`, `start` and `end` describe it. From `w1.4` a tape has its own
//! [Tape::id] and lists all its runs in [Tape::runs]; the first four fields then describe its first run and its whole
//! span, so an older reader still finds a tape.

use eventfull_core::RunId;
use ww_api::prelude::*;
use ww_si::Nanos;

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE): `sw_items::Tape`.
pub const TAPE_PATH: &str = "Tape";

/// Longest name of a tape, in bytes.
pub const NAME_MAX: usize = 64;

/// Most runs of one tape.
pub const RUNS_MAX: usize = 256;

/// Longest name of the file a run read, in bytes.
pub const FILE_NAME_MAX: usize = 255;

/// One tape, as the project stores it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Tape<'i> {
    /// Its first run; up to `w1.3` the run that holds all its tracks.
    pub run: RunId,
    /// How its first run began.
    pub kind: TapeKind,
    /// Its name.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// When it began, from the zero of the session that wrote it.
    pub start: Nanos<i64>,
    /// When its last run stopped, from the same zero; none while a run was written.
    pub end: Option<Nanos<i64>>,
    /// Its number in the project, which no other tape of it takes; none up to `w1.3`, whose tapes the session
    /// numbers in the order of their start.
    #[since = "w1.4"]
    #[default = None]
    pub id: Option<u32>,
    /// Its runs, oldest first; empty up to `w1.3`, whose tape is the one run [Tape::run].
    #[since = "w1.4"]
    #[default = Default::default()]
    pub runs: MaxLen<RefVec<'i, TapeRun>, RUNS_MAX>,
    /// New runs of the session join it: the session's first tape, not one a heavy source or an extract made.
    #[since = "w1.4"]
    #[default = false]
    pub gathers: bool,
    /// The names of the files its runs of [TapeKind::File] read, so several on one track are told apart (FILE-4);
    /// empty up to `w1.6`.
    #[since = "w1.7"]
    #[default = Default::default()]
    pub files: MaxLen<RefVec<'i, RunFile<'i>>, RUNS_MAX>,
}

/// The name of the file a run of a tape read (FILE-4).
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RunFile<'i> {
    /// The run.
    pub run: RunId,
    /// The file's name, without its folder.
    pub name: MaxLen<&'i str, FILE_NAME_MAX>,
    /// What dated the run where it stands: none for a run placed by hand, or written before `w1.10` (FILE-13).
    #[since = "w1.10"]
    #[default = None]
    pub dated: Option<FileDate>,
    /// When the file says it was made, which stays as the run is moved: none for a file without a date, one placed by hand,
    /// or a run moved before `w1.28` (FILE-13).
    #[since = "w1.28"]
    #[default = None]
    pub own_date: Option<OwnDate>,
}

/// When a file says it was made, and what of it says so.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct OwnDate {
    /// The time its run stood at as it opened, UTC since the Unix epoch.
    pub at: Nanos<i64>,
    /// What says so.
    pub said: FileDate,
}

/// The dimension of a track that names the file it was read from.
pub const FILE_DIMENSION: &str = "file";

/// What says when a file was made, which dates the run that stands there (FILE-13).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum FileDate {
    /// A Broadcast WAV's `bext` origination date and time.
    Bext,
    /// A WAV's `LIST` `INFO` creation date (`ICRD`).
    ListInfo,
    /// A FLAC file's `DATE` tag.
    FlacTag,
    /// The time the file was last modified, which a copy or an edit changes.
    Modified,
    /// The times the packets of a capture have (NET-2).
    #[since = "w1.25"]
    Packets,
    /// The times a CAN log gives its frames (CAN-8).
    #[since = "w1.25"]
    CanLog,
    /// The times the messages of an MCAP file have (FILE-28).
    #[since = "w1.25"]
    Mcap,
}

/// The first time taken as a date, 1981-01-01 00:00 UTC, in nanoseconds since the Unix epoch (FILE-13). A device
/// without a set clock counts from its zero: the Unix epoch, the FAT file system's 1980-01-01, GPS's 1980-01-06. Its
/// files and runs carry such a time, a few days past that zero at most.
pub const DATED_FROM: Nanos<i64> = Nanos::new(347_155_200_000_000_000);

/// Whether `at`, UTC since the Unix epoch, is a date: not before [DATED_FROM].
pub fn is_date(at: &Nanos<i64>) -> bool {
    at.get() >= DATED_FROM.get()
}

/// One run of a tape: a recording, the acts of a bench, a file opened.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct TapeRun {
    /// The run.
    pub run: RunId,
    /// How it began.
    pub kind: TapeKind,
    /// When it began, from the zero of the session that wrote it.
    pub start: Nanos<i64>,
    /// When it stopped, from the same zero; none while it was written.
    pub end: Option<Nanos<i64>>,
}

/// How a run of a tape began.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum TapeKind {
    /// A recording started it.
    Recording,
    /// An act on hardware while nothing recorded.
    Bench,
    /// A file opened into the session, such as a sound file.
    #[since = "w1.2"]
    File,
}
