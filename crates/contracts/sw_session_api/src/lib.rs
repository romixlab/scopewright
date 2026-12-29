//! Session commands: open, save and close projects, tapes and sources, decoders, spectrograms, bursts, rates, comments,
//! undo, jobs and the change feed.
//!
//! [SessionApi] is the `session` area of the command API root (`sw_api`). `sw_session` does the work.
#![cfg_attr(not(feature = "std"), no_std)]

pub mod analyses;
mod compare;
pub mod exports;
pub mod history;
pub mod inputs;
pub mod jobs;
pub mod looks;
mod newer;
pub mod project;
pub mod sources;
pub mod tapes;
pub mod threads;

pub use analyses::*;
pub use compare::*;
pub use exports::*;
pub use history::*;
pub use inputs::*;
pub use jobs::*;
pub use looks::*;
pub use newer::*;
pub use project::*;
pub use sources::*;
pub use tapes::*;
pub use threads::*;

pub use sw_api_types::SESSION_NAME_MAX;

use sw_api_types::{
    ACTOR_NAME_MAX, ActorId, ApprovalId, EntryRef, LimitError, LookupError, MarkerKind, RunId, SessionId, SessionTime, SourceRef,
    TAPE_NAME_MAX, TapeId, Target, ThreadState, TimeRange, TrackRef,
};
#[cfg(feature = "std")]
use sw_api_types::{SourceRefOwned, TargetOwned};
use ww_api::prelude::*;
use ww_si::units::{Byte, Entry, Event, Item};
use ww_si::{Count, Index, Millis, Nanos, Permille, Secs, Seq};

mod bursts;
mod filter;
mod heat_map;
mod missing;
mod operator;
mod rate;
mod readings;
mod scripted;
mod spectrogram;
mod stray;
mod takes;
pub use bursts::{BURSTS_MAX, BurstsInfo, BurstsSettings, CENTROID_FFT_MAX, CENTROID_FFT_MIN, Db, Thresholds};
pub use filter::{FIELD_NAMES_MAX, FIELD_PATH_MAX, FILTER_LABEL_MAX, FILTERS_MAX, FieldFilter, FilterInfo, FilterSettings};
#[cfg(feature = "std")]
pub use filter::{FieldFilterOwned, FilterInfoOwned, FilterSettingsOwned};
pub use heat_map::{HEAT_MAP_BINS_MAX, HEAT_MAP_FIELD_MAX, HEAT_MAP_LABEL_MAX, HEAT_MAPS_MAX, HeatMapInfo, HeatMapSettings};
#[cfg(feature = "std")]
pub use heat_map::{HeatMapInfoOwned, HeatMapSettingsOwned};
#[cfg(feature = "std")]
pub use missing::MissingSourcesOwned;
pub use missing::{MISSING_MAX, MISSING_WHY_MAX, MissingCause, MissingSources};
pub use operator::{OPERATOR_LABEL_MAX, OPERATORS_MAX, Operator, OperatorInfo, OperatorSettings, SPLIT_CHANNELS_MAX};
#[cfg(feature = "std")]
pub use operator::{OperatorInfoOwned, OperatorSettingsOwned};
pub use rate::{RATES_MAX, RateInfo, RateSettings};
#[cfg(feature = "std")]
pub use rate::{RateInfoOwned, RateSettingsOwned};
pub use readings::{
    ChannelReading, INPUT_CHOICES_MAX, INPUT_USERS_MAX, INPUT_WHY_MAX, InputBlock, InputChoice, InputFormat, InputInfo, InputMode,
    InputRate, InputRecording, InputScale, InputSharing, InputState, InputUser, READING_CHANNELS_MAX, READING_MAX, READING_MIN,
    READINGS_SOURCES_MAX, SourceReading, WhenBack,
};
#[cfg(feature = "std")]
pub use readings::{
    ChannelReadingOwned, InputChoiceOwned, InputInfoOwned, InputScaleOwned, InputSharingOwned, InputUserOwned, SourceReadingOwned,
};
pub use scripted::{DecodeRate, SCRIPT_SETTINGS_MAX, SCRIPT_TRACKS_MAX, SCRIPTED_MAX, ScriptedInfo, ScriptedSettings};
#[cfg(feature = "std")]
pub use scripted::{ScriptedInfoOwned, ScriptedSettingsOwned};
pub use spectrogram::{FFT_MAX, FFT_MIN, SPECTROGRAMS_MAX, SpectrogramInfo, SpectrogramSettings, SpectrumEngine, SpectrumWindow};
#[cfg(feature = "std")]
pub use stray::StrayRunOwned;
pub use stray::{STRAYS_MAX, StrayRun};
pub use takes::{SourceTakes, TAKE_CHANNELS_OFF_MAX, TakeLayout, TakeOnto, TakeSpread};
#[cfg(feature = "std")]
pub use takes::{SourceTakesOwned, TakeLayoutOwned};

/// Most sessions one process keeps open.
pub const SESSIONS_MAX: usize = 16;
/// Longest notice, in bytes.
pub const NOTICE_MAX: usize = 256;
/// Most tapes of a session.
pub const TAPES_MAX: usize = 64;
/// Most runs of one tape.
pub const RUNS_MAX: usize = 256;
/// Most tracks one `extract_tape` takes.
pub const EXTRACT_TRACKS_MAX: usize = 256;
/// Most runs one `session.tapes.move_runs` moves.
pub const MOVE_RUNS_MAX: usize = 1024;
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
/// What the phase of a job that read a damaged sound file to its end begins with; what is missing follows (FILE-2).
pub const READ_BUT: &str = "read, but ";
/// Longest job error text, in bytes.
pub const JOB_ERROR_MAX: usize = 256;
/// Most spilled untitled projects offered back at start (PLAT-20).
pub const UNTITLED_MAX: usize = 32;
/// Most projects `session.recent` lists (PLAT-8).
pub const RECENT_MAX: usize = 64;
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

/// What a project in the recent list is (PLAT-8).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum RecentKind {
    /// Saved under a name, in the projects folder or where the person opened it from.
    Saved,
    /// Autosaved untitled: spilled to the untitled folder and left by an earlier quit or crash (PLAT-20).
    Untitled,
}

/// A project `session.recent` lists: `session.open` opens it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecentProject<'i> {
    /// Its path: a project file, or a folder under the untitled folder.
    pub path: ProjectPath<'i>,
    /// Saved under a name, or autosaved untitled.
    pub kind: RecentKind,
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
    /// Its project is written by another process: opened read-only, it follows the file and refuses every change.
    pub read_only: bool,
    /// It is a comparison of other projects (PLAT-32): `compared` says which.
    pub compares: bool,
    /// Its own colour, an index into the host's palette (PLAT-8): `None` for a read-only session never given one.
    pub colour: Option<Index<Entry, u8>>,
    /// Where its time 0 is in UTC, from the Unix epoch: a session time plus this is a date (FILE-13).
    pub zero: Nanos<i64>,
    /// The person looks at it. That may change at any moment: it says nothing about which project a call is for.
    pub in_front: bool,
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
    /// `session.project.spill` asked for it.
    Asked,
    /// A file opened into it spilled it first: asked to, or too large for its RAM limit (FILE-2).
    Opened,
    /// A comparison attached its project (PLAT-32).
    Compared,
    /// A span to save as a tape of its own did not fit its RAM limit (SCR-1).
    Copied,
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
    /// What says where it stands is when it happened; `None` for an undated run: a file without a date, or one placed
    /// or moved by hand (FILE-13).
    pub dated: Option<RunDate>,
}

/// What dates a run: where it stands is when it happened (FILE-13).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum RunDate {
    /// The clock it was written on, set on UTC: a recording, or the acts of a bench.
    Device,
    /// What the file it read says of when it was made.
    File(FileTimeSource),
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
    /// A sound file, by one of the endings `open_file` names: the job that reads it into the session.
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
    /// At the time the file says it was made, as `file_time` reads it; a file that holds no date is refused with
    /// `Undated`.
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
    /// How placing the file there widens the track; `None` when the track keeps how it stores a sample (FILE-10).
    pub widens: Option<Widening>,
}

/// How a file placed onto a track widens it, so that no sample loses a bit (FILE-10).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Widening {
    /// How every run on the track stores a sample then.
    pub to: SampleType,
    /// The runs on the track written anew that way.
    pub runs: Count<Entry, u32>,
    /// What the runs written anew add to the project.
    pub bytes: Count<Byte, u64>,
}

/// How a sound track stores a sample.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SampleType {
    /// A 16-bit integer.
    Int16,
    /// A 32-bit integer.
    Int32,
    /// A 32-bit float.
    Float32,
    /// A 64-bit float.
    Float64,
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
    /// A property of a device that is observed: a setting or a state, whose value holds until the next.
    Property,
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
    /// How a source of several channels is recorded onto tracks; `None` for one without a choice.
    pub takes: Option<SourceTakes<'i>>,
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
    /// The device lists it and does not have it: it answered so. Asked again once the device is connected again.
    NotOnDevice,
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
    /// The tapes: read `session.tapes.list` again.
    Tapes,
    /// The sources: read `session.sources.list` again.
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
    /// Comments or markers were put, changed or deleted: read `session.threads.list` or `session.threads.user_items`
    /// again.
    /// `session.history.revert` takes this entry back.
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
    /// windows counted (TL-17): read `session.jobs.list` and
    /// `session.analyses.list` again.
    Jobs,
    /// The session's data moved to disk, or it holds its most in RAM (PLAT-8): read `session.project.storage` again.
    Storage,
    /// A session of the process opened, closed, or was saved under another name (PLAT-8): read `session.list`
    /// again.
    Sessions,
    /// A script was made, changed or removed, or a run of one started or ended (SCR-1): read `scripts.list` and
    /// `scripts.runs` again.
    Scripts,
    /// An entry of `data` was made, grew, changed or went (DATA-1): read `data.list` again.
    Data,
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
    /// Its id, which `edit_items`, `delete_items`, `set_marker_kind` and a target take.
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

    /// Shows the person a short notice, at most one per second from one caller.
    #[effect(edit)]
    fn notify(text: MaxLen<&'i str, NOTICE_MAX>) -> Result<(), SessionError>;

    /// Goes to a session: a person's window shows it. For an agent or a script it is the default from its next call on: where a
    /// call acts that names no project. A tool call goes to any open one with `project`, without this.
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

    /// Opens a new, empty session and shows it to a person who calls. The default of an agent
    /// or a script stays as it is: name the answer as `project` in the calls for it, or make it the default with `attach`.
    #[effect(edit)]
    fn new(name: MaxLen<&'i str, SESSION_NAME_MAX>) -> Result<SessionId, SessionError>;

    /// Opens the start page's demo as a new, untitled session and shows it to a person who calls (PLAT-60): each scene of
    /// the loop a tape of its own, written whole, and what the loop shows over it run as the caller's analyses. The empty
    /// session the person leaves closes. An agent or a script stays where it is, as with `new`.
    /// For a person at the app a pretend Portwright, product "portwright demo", is connected with it until the session closes
    /// (PLAT-10); an agent gets none.
    #[effect(edit)]
    fn demo() -> Result<SessionId, SessionError>;

    /// Opens a project file in a new session and shows it to a person who calls; also opens one of `session.untitled`'s.
    /// An agent or a script stays where it is, as with `new`.
    #[effect(edit)]
    fn open(path: ProjectPath<'i>) -> Result<SessionId, SessionError>;

    /// Compares the projects of `sessions` on one timeline (PLAT-32): a new comparison in the projects folder,
    /// `<first>-vs-<second>.compare.wwt`, attaches them, lined up by `alignment`, in a session a person who calls
    /// is shown, as with `new`; each compared session keeps a tab of the caller. A session kept in RAM spills to disk first,
    /// as a comparison reads a file. Unavailable without a disk.
    #[effect(persist)]
    fn compare(sessions: MaxLen<RefVec<'i, SessionId>, COMPARED_MAX>, alignment: Alignment<'i>) -> Result<SessionId, SessionError>;

    /// What the caller's comparison compares, and the layout of its view.
    #[effect(read)]
    fn compared() -> Result<Comparison<'i>, SessionError>;

    /// Lines up the projects of the caller's comparison anew: one entry per clock of each project that moves, each
    /// taken back by `undo`.
    #[effect(edit)]
    fn align(alignment: Alignment<'i>) -> Result<(), SessionError>;

    /// Keeps `layout` as the layout of the timeline of the caller's session, a comparison's too, in its project.
    #[effect(edit)]
    fn set_layout(layout: ViewLayout<'i>) -> Result<(), SessionError>;

    /// The spilled untitled projects left in the untitled folder by an earlier quit or crash, at most
    /// [UNTITLED_MAX]; those past `session.untitled_keep_days` or without tapes and user items were already removed
    /// at start (PLAT-20).
    #[effect(read)]
    fn untitled() -> MaxLen<RefVec<'i, UntitledInfo<'i>>, UNTITLED_MAX>;

    /// The projects to open again, newest first and at most [RECENT_MAX]: those saved in the projects folder and the
    /// spilled untitled ones of `session.untitled`, each marked which it is (PLAT-8, PLAT-20). A person also gets those they
    /// opened from elsewhere. Empty without a disk.
    #[effect(read)]
    fn recent() -> MaxLen<RefVec<'i, RecentProject<'i>>, RECENT_MAX>;

    /// Shows the projects folder in the system's file manager. Unavailable without a desktop to show it on.
    #[effect(actuate)]
    fn open_projects_folder() -> Result<(), SessionError>;

    /// Removes a spilled untitled project from the untitled folder without opening it.
    #[effect(destructive)]
    fn discard_untitled(path: ProjectPath<'i>) -> Result<(), SessionError>;

    /// The caller's entries taken back and done again, and the feed of what changed.
    ww_impl!(history: HistoryApi);

    /// The session's jobs: long commands in the background.
    ww_impl!(jobs: JobsApi);

    /// The session's analyses: spectrograms, bursts and rates, each run as jobs into a lane of its own.
    ww_impl!(analyses: AnalysesApi);

    /// The session's comment threads and markers.
    ww_impl!(threads: ThreadsApi);

    /// The session's sources and the decoders attached to them.
    ww_impl!(sources: SourcesApi);

    /// The inputs among them: their level without a recording, their rate and bits.
    ww_impl!(inputs: InputsApi);

    /// The session's tapes: listed, renamed, opened from files, split and removed.
    ww_impl!(tapes: TapesApi);

    /// The session's project: saved, moved to disk or closed, and where its data lies.
    ww_impl!(project: ProjectApi);

    /// The session's data written to files of other programs.
    ww_impl!(exports: ExportsApi);

    /// Which script shows the items of a track.
    ww_impl!(looks: LooksApi);

    /// Brings the shipped scripts of the demo back into the caller's session, where it is a demo that came with its tour as
    /// scripts (SCR-13): their texts, their names and their places on the timeline, those removed too. What else is in the project
    /// stays, and undo takes each step back.
    #[effect(edit)]
    fn reset_demo() -> Result<(), SessionError>;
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
    /// The file or track is no sound that can be read: WAV, RF64, W64, AIFF, CAF, FLAC, MP3, AAC-LC or Apple Lossless
    /// in MP4, Opus or Vorbis in Ogg, at most 2^32 samples, or a series of them.
    NotSound,
    /// The comment changed since it was read.
    Conflict,
    /// The track is no series of numbers the analysis reads, or the channel is past its channels.
    NotSeries,
    /// A run moves to another tape whole: name every track of it.
    PartOfRun,
    /// No such file opens: a project is `.wwt`, a sound `.wav`, `.flac`, `.ogg`, `.oga`, `.opus`, `.mp3`, `.m4a`,
    /// `.mp4`, `.aif`, `.aiff`, `.aifc`, `.caf`, `.w64` or `.rf64`.
    NotOpenable,
    /// The track is no events track the analysis reads: a series, or a state track.
    NotEvents,
    /// The file's samples take {bytes}, past the RAM limit session.memory_max of {memory_max}, with no disk to spill
    /// to.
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
    /// No such run of a file in the session, the file is still read, or its run stands where it was made.
    NotFileRun,
    /// The file holds no date, so it starts nowhere of its own: say where, at a time or after a track's end.
    Undated,
    /// The source has no channels to lay out on tracks.
    NoChannels,
    /// Every channel of the source is off: a recording needs one.
    NoChannelOn,
    /// {why}
    Export {
        /// Why the export was refused.
        why: ExportRefused,
    },
    /// The source is no input: it has no level to read.
    NoReading,
    /// The input offers no such rate and bits; `session.inputs.list` tells its choices.
    NoSuchFormat,
    /// Another program uses the input, and the caller did not ask to take it over.
    InUse,
    /// The input records: stop it first.
    Records,
    /// The events hold no number of that name, or several: `capture.fields` lists those a filter, a rate and a heat map take.
    NoField,
    /// A later change of the same stands in the way, and nothing was changed: take that one back first.
    ChangedSince {
        /// The later change, which `session.history.revert` takes.
        entry: EntryRef,
    },
    /// The project has no script of that number: `scripts.list` names those it has.
    UnknownScript,
    /// The script shows no items: a look is a script made with `used_as` `Look`.
    NotALook,
    /// The track holds samples: a look shows events.
    NoItems,
    /// The project file is damaged and does not open.
    DamagedProject,
    /// This project was saved by a newer Scopewright; update Scopewright to open it ({format}).
    NewerProject {
        /// What the file states of its format, and what this build reads.
        format: NewerFormat,
    },
}
ww_api::api_error!(SessionError);

/// `Session`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::SessionApi, local_trait = "Session");
}
#[cfg(feature = "local")]
pub use local::{Session, SessionDyn};
