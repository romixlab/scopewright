//! Session commands: open, save and close projects, tapes and sources, decoders, spectrograms, bursts, rates, comments,
//! undo, jobs and the change feed.
//!
//! [SessionApi] is the `session` area of the command API root (`sw_api`). `sw_session` does the work.
#![cfg_attr(not(feature = "std"), no_std)]

mod compare;
mod threads;

pub use compare::*;
pub use threads::*;

use sw_api_types::{
    ACTOR_NAME_MAX, ActorId, ApprovalId, EntryRef, LimitError, LookupError, MarkerKind, RunId, SessionId, SessionTime, SourceRef,
    TAPE_NAME_MAX, TapeId, Target, ThreadState, TimeRange, TrackRef,
};
#[cfg(feature = "std")]
use sw_api_types::{SourceRefOwned, TargetOwned};
use ww_api::prelude::*;
use ww_si::units::{Byte, Entry, Event, Item};
use ww_si::{Count, Index, Millis, Permille, Secs, Seq};

mod bursts;
mod rate;
mod spectrogram;
#[cfg(feature = "std")]
pub use bursts::BurstsPresetOwned;
pub use bursts::{
    BURSTS_MAX, BurstsInfo, BurstsPreset, BurstsSettings, CENTROID_FFT_MAX, CENTROID_FFT_MIN, Db, PRESET_NAME_MAX, PRESETS_MAX, Thresholds,
};
pub use rate::{FIELD_NAMES_MAX, FIELD_PATH_MAX, RATES_MAX, RateFilter, RateInfo, RateSettings};
#[cfg(feature = "std")]
pub use rate::{RateFilterOwned, RateInfoOwned, RateSettingsOwned};
pub use spectrogram::{FFT_MAX, FFT_MIN, SPECTROGRAMS_MAX, SpectrogramInfo, SpectrogramSettings, SpectrumEngine, SpectrumWindow};

/// Most sessions one process keeps open.
pub const SESSIONS_MAX: usize = 16;
/// Most tapes of a session.
pub const TAPES_MAX: usize = 64;
/// Most runs of one tape.
pub const RUNS_MAX: usize = 256;
/// Most tracks one `extract_tape` takes.
pub const EXTRACT_TRACKS_MAX: usize = 256;
/// Most sources of a session.
pub const SOURCES_MAX: usize = 256;
/// Most jobs listed.
pub const JOBS_MAX: usize = 32;
/// Most entries one edit or delete takes.
pub const ENTRIES_MAX: usize = 64;
/// Most sources one decoder takes as input.
pub const DECODER_INPUTS_MAX: usize = 8;
/// Most tags of a comment.
pub const TAGS_MAX: usize = 8;
/// Longest session name, in bytes.
pub const SESSION_NAME_MAX: usize = 64;
/// Longest path of a project file, or of another file opened into a session, in bytes.
pub const PROJECT_PATH_MAX: usize = 1024;
/// Longest source name, in bytes.
pub const SOURCE_NAME_MAX: usize = 64;
/// Longest decoder id, in bytes.
pub const DECODER_ID_MAX: usize = 64;
/// Longest serialized decoder parameters, in bytes.
pub const DECODER_PARAMS_MAX: usize = 4096;
/// Length of a decoder parameters type's hash, in bytes.
pub const PARAMS_HASH_LEN: usize = 8;
/// Longest comment, in bytes.
pub const COMMENT_MAX: usize = 4096;
/// Longest tag, in bytes.
pub const TAG_MAX: usize = 32;
/// Most comments and markers one page lists.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const USER_ITEMS_PAGE_MAX: usize = 50;
/// Longest command path of a job, in bytes.
pub const JOB_PATH_MAX: usize = 256;
/// Longest job phase text, in bytes.
pub const JOB_PHASE_MAX: usize = 64;
/// Longest job error text, in bytes.
pub const JOB_ERROR_MAX: usize = 256;
/// Most spilled untitled projects offered back at start (PLAT-20).
pub const UNTITLED_MAX: usize = 32;
/// Most tracks `onto_tracks` lists (FILE-5).
pub const ONTO_TRACKS_MAX: usize = 64;

/// Colours in the host's palette (PLAT-8): `session.set_colour` refuses an index past them.
pub const PROJECT_COLOURS_MAX: Count<Entry, u8> = Count::new(5);

/// The path of a project file; native only, the web build answers `Unsupported`.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ProjectPath<'i>(pub MaxLen<&'i str, PROJECT_PATH_MAX>);

/// The path of a file to open into the session, such as a sound file; native only, the web build answers
/// `Unsupported`.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FilePath<'i>(pub MaxLen<&'i str, PROJECT_PATH_MAX>);

/// A spilled untitled project left in the untitled folder by an earlier quit or crash, offered back at start;
/// `session.open` opens it, `session.discard_untitled` removes it unopened (PLAT-20).
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct UntitledInfo<'i> {
    /// Its path, under the untitled folder.
    pub path: ProjectPath<'i>,
    /// Its bytes on disk.
    pub bytes: Count<Byte, u64>,
    /// How long ago it was last written.
    pub age: Secs<u32>,
}

/// A session as the session list shows it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SessionInfo<'i> {
    /// Its id.
    pub id: SessionId,
    /// Its name: the project's file name, or the name given to `new`.
    pub name: MaxLen<&'i str, SESSION_NAME_MAX>,
    /// Where its project was opened or last saved.
    pub path: Option<ProjectPath<'i>>,
    /// It has changes not saved.
    pub unsaved: bool,
    /// Where its data lies and how much there is (PLAT-8).
    pub storage: Storage<'i>,
    /// Its project is written by another process: opened read-only, it follows the file and refuses every change.
    pub read_only: bool,
    /// It is a comparison of other projects (PLAT-32): `compared` says which.
    pub compares: bool,
    /// Its own colour, an index into the host's palette (PLAT-8): `None` for a read-only session never given one.
    pub colour: Option<Index<Entry, u8>>,
}

/// Where a session's data lies (PLAT-8).
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum Kept<'i> {
    /// In RAM alone: nothing of it is on disk yet.
    Memory,
    /// In the untitled folder on disk, not saved under a name.
    Spilled {
        /// The folder.
        path: ProjectPath<'i>,
        /// When and why it spilled; `None` while the spill settles.
        spill: Option<SpillNote>,
    },
    /// In its project, where it was opened or last saved.
    Saved,
}

/// When and why a session's data moved from RAM to the untitled folder (PLAT-8).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SpillNote {
    /// Why it spilled.
    pub why: SpillWhy,
    /// When it began, on the session's clock.
    pub at: SessionTime,
    /// Bytes it held in RAM then.
    pub in_memory: Count<Byte, u64>,
}

/// Why a session's data moved from RAM to the untitled folder (PLAT-8).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SpillWhy {
    /// Its data in RAM passed the setting `session.spill_bytes`, this many bytes.
    Size {
        /// The setting then.
        spill_bytes: Count<Byte, u64>,
    },
    /// Its data sat unsaved for the setting `session.spill_idle`, this many seconds.
    Idle {
        /// The setting then.
        spill_idle: Secs<u32>,
    },
    /// `session.spill` asked for it.
    Asked,
    /// A file opened into it spilled it first: asked to, or too large for its RAM limit (FILE-2).
    Opened,
    /// A comparison attached its project (PLAT-32).
    Compared,
}

/// How much data a session holds, and where (PLAT-8).
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Storage<'i> {
    /// Where it lies.
    pub kept: Kept<'i>,
    /// Bytes of its data, in RAM and on disk.
    pub bytes: Count<Byte, u64>,
    /// Bytes of its data in RAM.
    pub in_memory: Count<Byte, u64>,
    /// Most bytes it holds in RAM: the setting `session.memory_max` when it started.
    pub memory_max: Count<Byte, u64>,
    /// It holds `memory_max` in RAM: a recording stopped, and nothing more is written until it is spilled, saved
    /// under a name or closed.
    pub full: bool,
    /// A comparison attaches its project (PLAT-32): in RAM, it spilled to disk for that.
    pub compared: bool,
    /// What happens once it holds `memory_max` in RAM: the setting `session.memory_full` when it started (PLAT-39).
    pub at_limit: AtLimit,
    /// Bytes of its oldest data that left RAM at `memory_max`, since it started; they read as evicted holes and stay
    /// so in a saved project. Only a session that drops ([AtLimit::DropOldest]) drops them.
    pub dropped: Count<Byte, u64>,
    /// When it is expected to hold `memory_max`, at the rate it took data in over the last half minute: within the
    /// setting `session.memory_warn` alone, and never once it is full, drops or lies on disk (PLAT-39).
    pub full_in: Option<Secs<u32>>,
}

/// What a session in RAM does once it holds its RAM limit, the setting `session.memory_max` (PLAT-39).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum AtLimit {
    /// A recording stops; nothing is dropped.
    Stop,
    /// A recording goes on; the oldest data leaves RAM, counted in `Storage::dropped`, until the session spills.
    DropOldest,
}

/// A tape of the session: a named group of runs. Tape 1 gathers the bench's acts, the recordings and the files
/// opened; a source heavy from its start, or an extract, makes a tape of its own.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TapeInfo<'i> {
    /// Its id.
    pub tape: TapeId,
    /// Its name: "tape-2", or one given by `rename_tape`.
    pub name: MaxLen<&'i str, TAPE_NAME_MAX>,
    /// Where its first run starts on the session's timeline.
    pub start: SessionTime,
    /// Where its last run ends; `None` while one is written.
    pub end: Option<SessionTime>,
    /// Whether its place is estimated: a run of it is of a project saved before sessions had clocks of their own,
    /// placed by the file's time.
    pub estimated: bool,
    /// New runs join it.
    pub gathers: bool,
    /// Its runs, oldest first.
    pub runs: MaxLen<RefVec<'i, RunInfo>, RUNS_MAX>,
}

/// A run of a tape: one stretch the store wrote, its tracks named by `TrackRef::run`.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct RunInfo {
    /// Its id in the store.
    pub run: RunId,
    /// How it began.
    pub kind: RunKind,
    /// Where it starts on the session's timeline.
    pub start: SessionTime,
    /// Where it ends; `None` while it is written.
    pub end: Option<SessionTime>,
}

/// How a run began.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum RunKind {
    /// A recording of device streams.
    Recording,
    /// The acts on hardware while nothing recorded.
    Bench,
    /// A file opened into the session.
    File,
}

/// A file being read into the session: its job, and the run it fills.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct OpenedFile {
    /// The job that reads it, listed by `jobs`. Once it is done, its run is listed by `tapes`; cancelled or failed,
    /// the run is dropped.
    pub job: JobId,
    /// Its run, which joins a tape once the file is read.
    pub run: RunId,
    /// Bytes its samples take in the store; for a file whose header does not count its samples, the file's size.
    pub bytes: Count<Byte, u64>,
    /// It joins the gathering tape and is at least as large as the setting `session.new_tape_offer_bytes`: the
    /// app offers to move it to a tape of its own with `extract_tape` once it is read.
    pub offer_own_tape: bool,
}

/// What `open_file` opened (FILE-3).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum FileOpened {
    /// A project (`.wwt`): the new session the caller is bound to.
    Project(SessionId),
    /// A sound file (`.wav`, `.flac`): the job that reads it into the session.
    Sound(OpenedFile),
    /// Nothing was read: the file's samples take at least the setting `session.import_spill_bytes`, and the session
    /// lies in RAM with a disk to spill to. Ask the person, then open it again with `Spill::First` or `Spill::Later`.
    SpillAsked {
        /// Bytes its samples take in the store.
        bytes: Count<Byte, u64>,
    },
}

/// Whether a session in RAM spills to disk before a large file is read into it (FILE-2).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Spill {
    /// A file past the setting `session.import_spill_bytes` reads nothing and answers `FileOpened::SpillAsked`.
    Ask,
    /// The session spills to the untitled folder first, so RAM holds only the pieces in flight.
    First,
    /// The file is read into RAM; the session spills by itself past `session.spill_bytes`.
    Later,
}

/// Where a sound file placed onto a track starts (FILE-4).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum OntoStart {
    /// Right after the track's end: the end of the last run on it.
    Append,
    /// At a time of the session, such as where it was dropped.
    At(SessionTime),
    /// At the time the file says it was made, as `file_time` reads it.
    FileTime,
}

/// What says when a sound file was made (FILE-4). Each may be wrong: a tag holds no zone, a copy sets the time it was
/// modified anew.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum FileTimeSource {
    /// A Broadcast WAV's `bext` origination date and time.
    Bext,
    /// A WAV's `LIST` `INFO` creation date (`ICRD`), at midnight where it holds no time.
    ListInfo,
    /// A FLAC file's `DATE` tag, at midnight where it holds no time.
    FlacTag,
    /// The time the file was last modified.
    Modified,
}

/// When a sound file says it was made, on the session's clock, and what says so (FILE-4).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct FileTime {
    /// The time, on the session's clock: before its start for a file made before the session.
    pub at: SessionTime,
    /// What says so.
    pub source: FileTimeSource,
}

/// A track of the session a file can be placed onto, as `open_file_onto` takes it (FILE-5).
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct OntoTrack<'i> {
    /// The track, of the first run on it.
    pub track: TrackRef,
    /// The name of the file that started it, as its lane shows it.
    pub name: MaxLen<&'i str, TAPE_NAME_MAX>,
    /// Where the last run on it ends: where `OntoStart::Append` starts.
    pub end: SessionTime,
    /// Why `open_file_onto` refuses the file there, such as `OtherChannels`; `None` when it fits.
    pub refused: Option<SessionError>,
}

/// What a source is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SourceKind {
    /// A bus or port of a device: UART, I2C, GPIO.
    Port,
    /// A measurement of a device: power, an ADC channel.
    Meter,
    /// A decoder's output.
    Decoded,
    /// A track of a tape that has no live device.
    Tape,
}

/// A source of the session.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SourceInfo<'i> {
    /// The source.
    pub source: SourceRef<'i>,
    /// Its name as the Sources tree shows it: "pw0 UART0".
    pub name: MaxLen<&'i str, SOURCE_NAME_MAX>,
    /// What it is.
    pub kind: SourceKind,
    /// Its device is connected now.
    pub live: bool,
    /// Why `capture.record` cannot record it; `None` when it can.
    pub blocked: Option<RecordBlock>,
}

/// Why a source cannot be recorded.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = u4,
    display
)]
pub enum RecordBlock {
    /// The stream opens only with arguments.
    Arguments,
    /// The device's API has no stable wire version, so its items could not be read back later.
    WireLine,
}

/// A decoder's parameters: the bytes of its own parameters type and that type's hash.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct DecoderParams<'i> {
    /// The hash of the parameters type, from `library.decoder`.
    pub type_hash: [u8; PARAMS_HASH_LEN],
    /// The serialized parameters.
    pub bytes: MaxLen<RefVec<'i, u8>, DECODER_PARAMS_MAX>,
}

/// A decoder attached to sources, numbered by the session.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct AttachmentId(pub u32);

/// A job, numbered by the session.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct JobId(pub u32);

/// A decoder attached, with the job decoding the stored data.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Attached {
    /// The attachment.
    pub attachment: AttachmentId,
    /// The job decoding stored data; `None` when there is none.
    pub job: Option<JobId>,
}

/// Where a job stands.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum JobState<'i> {
    /// It runs.
    Running,
    /// It finished.
    Done,
    /// It failed.
    Failed {
        /// The error's text.
        error: MaxLen<&'i str, JOB_ERROR_MAX>,
    },
    /// It was cancelled.
    Cancelled,
}

/// A long command running in the background.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct JobInfo<'i> {
    /// Its id.
    pub id: JobId,
    /// The command that started it.
    pub path: MaxLen<&'i str, JOB_PATH_MAX>,
    /// Who started it.
    pub actor: ActorId,
    /// How much is done.
    pub done: Permille<u16>,
    /// What it does now: "decoding", "writing".
    pub phase: MaxLen<&'i str, JOB_PHASE_MAX>,
    /// Where it stands.
    pub state: JobState<'i>,
}

/// Most changes the session keeps for a resume; a resume from before them gets [ChangeKind::Gap] first.
pub const CHANGES_KEPT_MAX: usize = 4096;

/// Appends to one track while recording fold into one change per this time.
pub const CHANGE_FOLD: Millis<u32> = Millis::new(250);

/// A point in a session's change feed.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Revision {
    /// The session.
    pub session: SessionId,
    /// The change's position: rises by one per change.
    pub seq: Seq<Event, u64>,
}

/// One change of the session.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Change {
    /// Its revision.
    pub rev: Revision,
    /// What changed.
    pub what: ChangeKind,
}

/// What changed; the reader follows with a bounded read.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum ChangeKind {
    /// The tapes: read `session.tapes` again.
    Tapes,
    /// The sources: read `session.sources` again.
    Sources,
    /// The capture state: read `capture.state` again.
    Capture,
    /// Items were added to a track.
    Items {
        /// The track.
        track: TrackRef,
        /// The time range they cover.
        range: TimeRange,
        /// How many were added.
        added: Count<Item, u32>,
    },
    /// Comments or markers were put, changed or deleted: read `session.threads` or `session.user_items` again. `session.revert` takes this
    /// entry back.
    Entry(EntryRef),
    /// The shared view.
    View,
    /// The layout.
    Layout,
    /// The devices found.
    Devices,
    /// The roles and their devices.
    Roles,
    /// An approval was asked or answered.
    Approval(ApprovalId),
    /// The grants.
    Grants,
    /// The actors.
    Actors,
    /// The resume point is gone: read everything again.
    Gap,
    /// A job started, moved on or ended, a spectrogram's track was written (TL-10), bursts were found (TL-15) or
    /// windows counted (TL-17): read `session.jobs`, `session.spectrograms`, `session.bursts` and `session.rates`
    /// again.
    Jobs,
    /// The session's data moved to disk, or it holds its most in RAM (PLAT-8): read `session.current` again.
    Storage,
    /// A session of the process opened, closed, or was saved under another name (PLAT-8): read `session.list`
    /// again.
    Sessions,
}

/// What a user item says.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum UserItemKind<'i> {
    /// A comment, or a reply to one.
    Comment {
        /// Its text; one another program wrote is cut at [COMMENT_MAX].
        text: MaxLen<&'i str, COMMENT_MAX>,
        /// Its tags.
        tags: MaxLen<RefVec<'i, MaxLen<&'i str, TAG_MAX>>, TAGS_MAX>,
        /// The thread's state it set: a resolve or a reopen.
        state: Option<ThreadState>,
    },
    /// A marker.
    Marker {
        /// Its name; one another program wrote is cut at [COMMENT_MAX].
        name: MaxLen<&'i str, COMMENT_MAX>,
        /// What it marks.
        kind: MarkerKind,
    },
}

/// A comment or marker of the project.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct UserItemInfo<'i> {
    /// Its id, which `edit_items`, `delete_items` and a target take.
    pub id: EntryRef,
    /// The entry that last changed it, which `revert` takes.
    pub changed: EntryRef,
    /// Who put it.
    pub actor: ActorId,
    /// That actor's name; `None` when the project does not know it.
    pub author: Option<MaxLen<&'i str, ACTOR_NAME_MAX>>,
    /// What it is on, for a reply the comment it answers; none for the whole session. `None` for a target this version
    /// cannot name.
    pub targets: MaxLen<RefVec<'i, Option<Target<'i>>>, TARGETS_MAX>,
    /// From the start of its first target to the end of its last on the session's timeline, for a reply its
    /// thread's; `None` when none is on it.
    pub range: Option<TimeRange>,
    /// What it says.
    pub what: UserItemKind<'i>,
}

/// One page of comments and markers.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct UserItemPage<'i> {
    /// The items, at most [USER_ITEMS_PAGE_MAX]; long texts end a page early.
    pub items: MaxLen<RefVec<'i, UserItemInfo<'i>>, USER_ITEMS_PAGE_MAX>,
    /// The cursor of the next page; `None` after the last.
    pub next: Option<EntryRef>,
}

/// Commands on the sessions of the process and on the caller's session.
#[ww_trait(local = "Session")]
pub trait SessionApi {
    /// The sessions open in the process, at most [SESSIONS_MAX].
    #[effect(read)]
    fn list() -> MaxLen<RefVec<'i, SessionInfo<'i>>, SESSIONS_MAX>;

    /// The caller's session.
    #[effect(read)]
    fn current() -> Result<SessionInfo<'i>, SessionError>;

    /// The other open sessions similar to the caller's: the same set of device and file track keys, Who tracks
    /// aside. A session without such tracks is similar to none.
    #[effect(read)]
    fn similar() -> Result<MaxLen<RefVec<'i, SessionId>, SESSIONS_MAX>, SessionError>;

    /// Binds the caller's connection to a session.
    #[effect(edit)]
    fn attach(session: SessionId) -> Result<(), SessionError>;

    /// Keeps a tab of the caller on a session (PLAT-8): a connection of the caller's actor bound to it, so the session
    /// stays open while it holds nothing and the caller is elsewhere. The tab ends with its session, or when the caller
    /// opens a project from it while it holds nothing. A second call for the same session does nothing.
    #[effect(edit)]
    fn tab(session: SessionId) -> Result<(), SessionError>;

    /// Gives `session` colour `index` into the host's palette (PLAT-8), kept in its project across save and
    /// reopen; refused past [PROJECT_COLOURS_MAX]. The tab's menu calls this on the project it belongs to.
    #[effect(edit)]
    fn set_colour(session: SessionId, index: Index<Entry, u8>) -> Result<(), SessionError>;

    /// Opens a new, empty session and binds the caller to it.
    #[effect(edit)]
    fn new(name: MaxLen<&'i str, SESSION_NAME_MAX>) -> Result<SessionId, SessionError>;

    /// Opens a project file in a new session and binds the caller to it; also opens one of `session.untitled`'s.
    #[effect(edit)]
    fn open(path: ProjectPath<'i>) -> Result<SessionId, SessionError>;

    /// Compares the projects of `sessions` on one timeline (PLAT-32): a new comparison in the projects folder,
    /// `<first>-vs-<second>.compare.wwt`, attaches them, lined up by `alignment`, in a session the caller is bound to;
    /// each compared session keeps a tab of the caller. A session kept in RAM spills to disk first, as a comparison
    /// reads a file. Unavailable without a disk.
    #[effect(persist)]
    fn compare(sessions: MaxLen<RefVec<'i, SessionId>, COMPARED_MAX>, alignment: Alignment<'i>) -> Result<SessionId, SessionError>;

    /// What the caller's comparison compares, and the layout of its view.
    #[effect(read)]
    fn compared() -> Result<Comparison<'i>, SessionError>;

    /// Lines up the projects of the caller's comparison anew: one entry per clock of each project that moves, each
    /// taken back by `undo`.
    #[effect(edit)]
    fn align(alignment: Alignment<'i>) -> Result<(), SessionError>;

    /// Keeps `layout` as the layout of the caller's comparison's view, in its file.
    #[effect(edit)]
    fn set_layout(layout: ViewLayout<'i>) -> Result<(), SessionError>;

    /// The spilled untitled projects left in the untitled folder by an earlier quit or crash, at most
    /// [UNTITLED_MAX]; those past `session.untitled_keep_days` or without tapes and user items were already removed
    /// at start (PLAT-20).
    #[effect(read)]
    fn untitled() -> MaxLen<RefVec<'i, UntitledInfo<'i>>, UNTITLED_MAX>;

    /// Removes a spilled untitled project from the untitled folder without opening it.
    #[effect(destructive)]
    fn discard_untitled(path: ProjectPath<'i>) -> Result<(), SessionError>;

    /// Saves the session's project where it was opened or last saved. A recording goes on into it.
    #[effect(persist)]
    fn save() -> Result<(), SessionError>;

    /// Saves the session's project to a new file and goes on there; refuses a file that exists. A recording of a
    /// session kept in RAM or in the untitled folder goes on into it; one of a project opened from a file is refused
    /// for now (PLAT-25).
    #[effect(persist)]
    fn save_as(path: ProjectPath<'i>) -> Result<(), SessionError>;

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

    /// The session's tapes, at most [TAPES_MAX].
    #[effect(read)]
    fn tapes() -> Result<MaxLen<RefVec<'i, TapeInfo<'i>>, TAPES_MAX>, SessionError>;

    /// Renames a tape.
    #[effect(edit)]
    fn rename_tape(tape: TapeId, name: MaxLen<&'i str, TAPE_NAME_MAX>) -> Result<(), SessionError>;

    /// Opens a sound file (WAV, FLAC) into the session as a run of the gathering tape, or of a tape of its own when
    /// `own_tape`, a track holding its samples, from `start` or else from now. A job reads it; the run joins its tape
    /// once read. A session without a disk refuses a file that does not fit its RAM limit with `NoRoom`, before
    /// reading. An agent's path is relative to the app's sounds folder. A recording goes on meanwhile.
    #[effect(edit)]
    fn open_sound(path: FilePath<'i>, start: Option<SessionTime>, own_tape: bool) -> Result<OpenedFile, SessionError>;

    /// Opens the file at `path` by its extension: a project (`.wwt`) in a new session the caller is bound to, as
    /// `open` does; a sound file (`.wav`, `.flac`) into the session, as `open_sound` does on the gathering tape, a
    /// large one first spilling the session as `spill` says. A sound starts at `at`, else at the time its own header
    /// says (a Broadcast WAV's `bext` origination), else now. Any other extension is refused with `NotOpenable`. An
    /// agent's path is relative to the app's folders (AI-9).
    #[effect(edit)]
    fn open_file(path: FilePath<'i>, at: Option<SessionTime>, spill: Spill) -> Result<FileOpened, SessionError>;

    /// Opens the sound file at `path` onto the sound track `track` of an earlier file, as `open_file` does a sound
    /// (FILE-4): its run joins the tape of the track's run and shows on the same lane, over its own span, from `start`.
    /// The run keeps its own file's name. A track of no sound file is refused with `NotSound`, a file of another
    /// channel count with `OtherChannels`; any rate fits. A large file asks first as `open_file` does.
    #[effect(edit)]
    fn open_file_onto(path: FilePath<'i>, track: TrackRef, start: OntoStart, spill: Spill) -> Result<FileOpened, SessionError>;

    /// When the sound file at `path` says it was made, and what says so (FILE-4): its `bext`, else its `ICRD`, else
    /// its FLAC `DATE` tag, else the time it was last modified. An agent's path is as `open_file` takes it.
    #[effect(read)]
    fn file_time(path: FilePath<'i>) -> Result<FileTime, SessionError>;

    /// The tracks of the session that hold files of the kind of the file at `path`, which `open_file_onto` places it
    /// onto (FILE-5): for a sound, the sound tracks, oldest first, each with why it would refuse the file there. A path
    /// of no kind a track holds is refused with `NotOpenable`. An agent's path is as `open_file` takes it.
    #[effect(read)]
    fn onto_tracks(path: FilePath<'i>) -> Result<MaxLen<RefVec<'i, OntoTrack<'i>>, ONTO_TRACKS_MAX>, SessionError>;

    /// Removes run `run` of a file opened into the session, from its tape and its lane (FILE-4), so it can be opened
    /// again elsewhere; a tape left without runs goes. Refused with `NotFileRun` for any other run, and for a file
    /// still read.
    #[effect(destructive)]
    fn remove_file_run(run: RunId) -> Result<(), SessionError>;

    /// Moves the runs of `tracks` to a new tape named `name`, else "tape-N", as one entry that `undo` takes back. A
    /// run moves whole, so `tracks` names every track of each; a tape left without runs goes.
    #[effect(edit)]
    fn extract_tape(
        tracks: MaxLen<RefVec<'i, TrackRef>, EXTRACT_TRACKS_MAX>,
        name: Option<MaxLen<&'i str, TAPE_NAME_MAX>>,
    ) -> Result<TapeId, SessionError>;

    /// Removes a tape and its tracks from the session.
    #[effect(destructive)]
    fn remove_tape(tape: TapeId) -> Result<(), SessionError>;

    /// The session's sources, at most [SOURCES_MAX].
    #[effect(read)]
    fn sources() -> Result<MaxLen<RefVec<'i, SourceInfo<'i>>, SOURCES_MAX>, SessionError>;

    /// Attaches a decoder to sources; decoding stored data runs as a job.
    #[effect(edit, job)]
    fn attach_decoder(
        decoder: MaxLen<&'i str, DECODER_ID_MAX>,
        inputs: MaxLen<RefVec<'i, SourceRef<'i>>, DECODER_INPUTS_MAX>,
        params: DecoderParams<'i>,
    ) -> Result<Attached, SessionError>;

    /// Detaches a decoder and drops the tracks it made.
    #[effect(edit)]
    fn detach_decoder(attachment: AttachmentId) -> Result<(), SessionError>;

    /// The comment threads of the project that `query` names, of every actor, by the id of their first comment. The
    /// page starts after the thread `after` and holds at most `limit`.
    #[effect(read)]
    fn threads(query: ThreadQuery<'i>, after: Option<EntryRef>, limit: u16) -> Result<ThreadPage<'i>, SessionError>;

    /// The comments and markers of the project, of every actor, ordered by id. The page starts after the item `after`
    /// and holds at most `limit`.
    #[effect(read)]
    fn user_items(after: Option<EntryRef>, limit: u16) -> Result<UserItemPage<'i>, SessionError>;

    /// Starts a comment thread on `targets` and returns its id; no target: about the whole session. On a comment
    /// alone it is a reply to that comment's thread, which has no tags. In a comparison, a comment on tracks of one
    /// compared project alone goes into that project.
    #[effect(edit)]
    fn comment(
        targets: MaxLen<RefVec<'i, Target<'i>>, TARGETS_MAX>,
        text: MaxLen<&'i str, COMMENT_MAX>,
        tags: MaxLen<RefVec<'i, MaxLen<&'i str, TAG_MAX>>, TAGS_MAX>,
    ) -> Result<EntryRef, SessionError>;

    /// Replies to the thread of the comment `thread` and returns the reply's id. With `state` it resolves or reopens
    /// the thread too, and the text may be blank.
    #[effect(edit)]
    fn reply(thread: EntryRef, text: MaxLen<&'i str, COMMENT_MAX>, state: Option<ThreadState>) -> Result<EntryRef, SessionError>;

    /// Resolves the thread of the comment `thread`, or with `resolved` false opens it again: a reply without text.
    #[effect(edit)]
    fn resolve(thread: EntryRef, resolved: bool) -> Result<EntryRef, SessionError>;

    /// Changes a comment's text and tags; a reply has no tags. With `read_at`, the version read (its `changed`), a
    /// change since refuses with `Conflict`.
    #[effect(edit)]
    fn edit_comment(
        post: EntryRef,
        read_at: Option<EntryRef>,
        text: MaxLen<&'i str, COMMENT_MAX>,
        tags: MaxLen<RefVec<'i, MaxLen<&'i str, TAG_MAX>>, TAGS_MAX>,
    ) -> Result<(), SessionError>;

    /// Adds `targets` to the thread of the comment `thread`, those it is not on yet. `read_at` as for `edit_comment`.
    #[effect(edit)]
    fn add_targets(
        thread: EntryRef,
        read_at: Option<EntryRef>,
        targets: MaxLen<RefVec<'i, Target<'i>>, TARGETS_MAX>,
    ) -> Result<(), SessionError>;

    /// Takes the target at `index` of the thread's `targets` off the thread of the comment `thread`. `read_at` as for
    /// `edit_comment`.
    #[effect(edit)]
    fn remove_target(thread: EntryRef, read_at: Option<EntryRef>, index: Index<Item, u8>) -> Result<(), SessionError>;

    /// Changes the text of comments and the name of markers, of any actor: all of them, or none.
    #[effect(edit)]
    fn edit_items(entries: MaxLen<RefVec<'i, EntryRef>, ENTRIES_MAX>, text: MaxLen<&'i str, COMMENT_MAX>) -> Result<(), SessionError>;

    /// Deletes comments, with their replies, and markers, of any actor: all of them, or none.
    #[effect(edit)]
    fn delete_items(entries: MaxLen<RefVec<'i, EntryRef>, ENTRIES_MAX>) -> Result<(), SessionError>;

    /// Undoes the caller's own last entry: a comment, marker, edit, delete or revert.
    #[effect(edit)]
    fn undo() -> Result<(), SessionError>;

    /// Redoes the caller's own last undone entry.
    #[effect(edit)]
    fn redo() -> Result<(), SessionError>;

    /// Reverts an entry of any actor. The id of a comment or marker stands for the entry that last changed it, or that
    /// deleted it.
    #[effect(edit)]
    fn revert(entry: EntryRef) -> Result<(), SessionError>;

    /// Computes the spectrogram of the lane of a sound track as jobs, shown as a heat-map lane while it grows (TL-10):
    /// a part per sound file placed on the track, over that file's span (TL-244). With the lane's settings only the
    /// parts it lacks are computed; other settings compute every part anew. Answers the job of `track`'s part.
    #[effect(edit, job)]
    fn spectrogram(track: TrackRef, settings: SpectrogramSettings) -> Result<JobId, SessionError>;

    /// The session's spectrograms, a part of a lane each, at most [SPECTROGRAMS_MAX].
    #[effect(read)]
    fn spectrograms() -> Result<MaxLen<RefVec<'i, SpectrogramInfo>, SPECTROGRAMS_MAX>, SessionError>;

    /// Drops the spectrogram of the lane of sound track `track`, every part: their jobs are cancelled and their lane
    /// goes. Removing the tape or a file placed on the track drops its parts too.
    #[effect(edit)]
    fn drop_spectrogram(track: TrackRef) -> Result<(), SessionError>;

    /// Finds the bursts of the lane of a series track as jobs, shown as an events lane under it while they are found
    /// (TL-15): a span per burst with its peak, rise, energy and centroid; a part per run placed on the track (TL-244).
    /// With the lane's settings only the parts it lacks are found; other settings find every part anew. Answers the
    /// job of `track`'s part.
    #[effect(edit, job)]
    fn find_bursts(track: TrackRef, settings: BurstsSettings) -> Result<JobId, SessionError>;

    /// The session's bursts results, a part of a lane each, at most [BURSTS_MAX], those of an opened project among
    /// them.
    #[effect(read)]
    fn bursts() -> Result<MaxLen<RefVec<'i, BurstsInfo>, BURSTS_MAX>, SessionError>;

    /// Drops the bursts of the lane of series track `track`, every part: their jobs are cancelled and their lane goes.
    /// Removing the tape or a file placed on the track drops its parts too.
    #[effect(edit)]
    fn drop_bursts(track: TrackRef) -> Result<(), SessionError>;

    /// Counts the events of the lane of an events track per window as jobs, shown as a series lane under it while it
    /// grows (TL-17): bursts, decoded frames, edges, log lines; with a filter only those whose field is in its range. A
    /// part per run placed on the track (TL-244): with the lane's settings only the parts it lacks are counted; other
    /// settings count every part anew. Answers the job of `track`'s part.
    #[effect(edit, job)]
    fn count_rate(track: TrackRef, settings: RateSettings<'i>) -> Result<JobId, SessionError>;

    /// The session's rate results, a part of a lane each, at most [RATES_MAX], those of an opened project among them.
    #[effect(read)]
    fn rates() -> Result<MaxLen<RefVec<'i, RateInfo<'i>>, RATES_MAX>, SessionError>;

    /// Drops the rate of the lane of events track `track`, every part: their jobs are cancelled and their lane goes.
    /// Removing the tape or a file placed on the track drops its parts too.
    #[effect(edit)]
    fn drop_rate(track: TrackRef) -> Result<(), SessionError>;

    /// Keeps derived track `track`, a spectrogram's, bursts' or rate's, with the project from now on: its data is
    /// saved whatever its kind's `analysis.<kind>.save` says (TL-242). A result whose data was saved already stays so.
    #[effect(edit)]
    fn keep_derived(track: TrackRef) -> Result<(), SessionError>;

    /// The named presets of the bursts' settings, from the app's settings, at most [PRESETS_MAX].
    #[effect(read)]
    fn bursts_presets() -> Result<MaxLen<RefVec<'i, BurstsPreset<'i>>, PRESETS_MAX>, SessionError>;

    /// The session's jobs, running and recently ended, at most [JOBS_MAX].
    #[effect(read)]
    fn jobs() -> Result<MaxLen<RefVec<'i, JobInfo<'i>>, JOBS_MAX>, SessionError>;

    /// One job.
    #[effect(read)]
    fn job(job: JobId) -> Result<JobInfo<'i>, SessionError>;

    /// Cancels a job; a dropped connection never does.
    #[effect(edit)]
    fn cancel_job(job: JobId) -> Result<(), SessionError>;

    /// The session's changes after `after`, or from now on: what changed, never the data.
    #[effect(read)]
    #[stream(Change, reliable)]
    fn changes(after: Option<Revision>) -> Result<(), SessionError>;
}

/// Why a session command failed.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum SessionError {
    /// {lookup}
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// {limit}
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// No file at that path.
    NotFound,
    /// A file exists at that path.
    Exists,
    /// The file could not be read or written.
    Io,
    /// The file is not a Scopewright project.
    NotAProject,
    /// The path lies outside the folders the caller may use.
    PathRefused,
    /// Nothing to undo or redo.
    NothingToUndo,
    /// No such decoder.
    UnknownDecoder,
    /// The parameters do not match the decoder's parameters type.
    WrongParams,
    /// No such job or attachment.
    UnknownJob,
    /// The file or track is no sound that can be read: WAV or FLAC, at most 2^32 samples, or a series of them.
    NotSound,
    /// The comment changed since it was read.
    Conflict,
    /// The track is no series of numbers the analysis reads, or the channel is past its channels.
    NotSeries,
    /// A run moves to another tape whole: name every track of it.
    PartOfRun,
    /// No such file opens: a project is `.wwt`, a sound `.wav` or `.flac`.
    NotOpenable,
    /// The track is no events track the analysis reads: a series, or a state track.
    NotEvents,
    /// The file's samples take {bytes}, past the RAM limit session.memory_max of {memory_max}, with no disk to spill to.
    NoRoom {
        /// Bytes the file's samples take.
        bytes: Count<Byte, u64>,
        /// Most bytes the session holds in RAM.
        memory_max: Count<Byte, u64>,
    },
    /// {why}
    Compare {
        /// Why the comparison was refused.
        why: CompareError,
    },
    /// The file holds {file} channels, the track {track}: a sound goes onto a track of as many channels.
    OtherChannels {
        /// Channels of the track.
        track: u16,
        /// Channels of the file.
        file: u16,
    },
    /// No such run of a file in the session, or the file is still read.
    NotFileRun,
}
ww_api::api_error!(SessionError);

/// `Session`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::SessionApi, local_trait = "Session");
}
#[cfg(feature = "local")]
pub use local::{Session, SessionDyn};
