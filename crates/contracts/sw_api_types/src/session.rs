//! What the session's areas share: its jobs, the files it opens, and why a command of it failed.

use eventfull_core::EntryRef;
use ww_api::prelude::*;
use ww_si::units::{Byte, Channel, Entry, Item, Sample};
use ww_si::{Bytes, Count, Index};

use crate::errors::{LimitError, LookupError};
use crate::newer::NewerFormat;

/// Longest path of a project file, or of another file opened into a session, in bytes.
pub const PROJECT_PATH_MAX: usize = 1024;

/// The path of a file to open into the session, such as a sound file; native only, the web build answers
/// `Unsupported`.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FilePath<'i>(pub MaxLen<&'i str, PROJECT_PATH_MAX>);

/// A job, numbered by the session.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct JobId(pub u32);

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
    #[display(
        "The file or track is no sound that can be read: WAV, RF64, W64, AIFF, CAF, FLAC, MP3, AAC-LC or Apple Lossless in MP4, Opus or Vorbis in Ogg, at most 2^32 samples, or a series of them."
    )]
    NotSound,
    /// The comment changed since it was read.
    Conflict,
    /// The track is no series of numbers the analysis reads, or the channel is past its channels.
    NotSeries,
    /// A run moves to another tape whole: name every track of it.
    PartOfRun,
    /// No such file opens: a project is `.wwt`, a sound `.wav`, `.flac`, `.ogg`, `.oga`, `.opus`, `.mp3`, `.m4a`,
    /// `.mp4`, `.aif`, `.aiff`, `.aifc`, `.caf`, `.w64` or `.rf64`.
    #[display(
        "No such file opens: a project is `.wwt`, a sound `.wav`, `.flac`, `.ogg`, `.oga`, `.opus`, `.mp3`, `.m4a`, `.mp4`, `.aif`, `.aiff`, `.aifc`, `.caf`, `.w64` or `.rf64`."
    )]
    NotOpenable,
    /// The track is no events track the analysis reads: a series, or a state track.
    NotEvents,
    /// The file's samples take {bytes}, past the RAM limit session.memory_max of {memory_max}, with no disk to spill
    /// to.
    #[display("The file's samples take {bytes}, past the RAM limit session.memory_max of {memory_max}, with no disk to spill to.")]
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
    /// The capture has {levels} levels, one for each sample of each line, and a capture holds at most {levels_max}: take fewer
    /// samples or fewer lines.
    #[display(
        "The capture has {levels} levels, one for each sample of each line, and a capture holds at most {levels_max}: take fewer samples or fewer lines."
    )]
    TooManyLevels {
        /// The levels of the capture asked for.
        levels: Count<Item, u64>,
        /// The most a capture holds.
        levels_max: Count<Item, u64>,
    },
    /// The analyzer takes a capture already: cancel its job, or wait until it ends.
    AnalyzerBusy,
    /// The items of the track do not split into lanes: they are plain numbers or texts, or a look shows them.
    NotSplit,
    /// The items have no part with a lane of that path: `session.splits.read` lists them.
    UnknownPart,
    /// A column of a table has no time: it goes on an axis of the plot of a table.
    ColumnHasNoTime,
    /// The two fields have different units: only one of the same unit is drawn over another.
    OtherUnit,
    /// The field is no number: a state or a text has a lane of its own.
    FieldNotNumber,
    /// The items of the track have no such field: `session.fields.of_track` lists them.
    UnknownField,
    /// The track holds samples, whose lane draws them already: put them on an axis of an XY view.
    SamplesHaveLane,
    /// The track counts a clock of its own: only fields on the clock of the session share a view.
    FieldOtherClock,
    /// {left} of ended recordings are in RAM only, as the disk of the project lacks {missing} of room. Nothing is lost and the
    /// project stays open: make room there, then save or close again.
    #[display(
        "{left} of ended recordings are in RAM only, as the disk of the project lacks {missing} of room. Nothing is lost and the project stays open: make room there, then save or close again."
    )]
    DiskFull {
        /// What is in RAM only.
        left: Count<Byte, u64>,
        /// The room missing for it on the disk of the project; 0 where the disk says it has enough and refuses all the same.
        missing: Count<Byte, u64>,
    },
    /// The project is saved, but its file did not open again to go on in. Nothing is written into it until you close it and
    /// open it again.
    #[display(
        "The project is saved, but its file did not open again to go on in. Nothing is written into it until you close it and open it again."
    )]
    NotOpenedAgain,
}
ww_api::api_error!(SessionError);

/// Why a comparison could not be made or changed.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum CompareError {
    /// A comparison takes two projects or more, each once.
    TooFew,
    /// The session is no comparison.
    NotComparison,
    /// A comparison compares projects, not comparisons.
    Nested,
    /// Two of the projects count one clock: one is a copy of the other, or both were saved before sessions had clocks
    /// of their own.
    #[display(
        "Two of the projects count one clock: one is a copy of the other, or both were saved before sessions had clocks of their own."
    )]
    SharedClock,
    /// A project has no marker among those named, or two markers are of one project.
    NoMarker,
    /// The tracks have fewer than two events each to pair, or are of one project.
    NoFit,
    /// The layout is no eventfull layout the app reads.
    NotLayout,
}
ww_api::api_error!(CompareError);

/// Why an export was refused.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32, display)]
pub enum ExportRefused {
    /// No such format: `session.exports.formats` lists them.
    UnknownFormat,
    /// This version does not know what is to be exported.
    UnknownKind,
    /// The settings are no JSON object of settings groups, or one is too long.
    Settings,
    /// The format does not write this with these settings: `session.exports.preview` says why.
    Unfit,
    /// An FFT has a power of two of points, from {min} to {max}.
    Fft {
        /// The fewest.
        min: Count<Sample, u32>,
        /// The most.
        max: Count<Sample, u32>,
    },
    /// The span holds too little of the series for a spectrum: {min} samples in a row at least.
    TooShort {
        /// The fewest samples.
        min: Count<Sample, u32>,
    },
    /// The runs in the span have different sample rates, or one real samples and another complex: take a span of one.
    MixedRates,
    /// The series has no channel {channel}.
    NoChannel {
        /// The channel asked for, counted from 0.
        channel: Index<Channel, u16>,
    },
    /// The text takes more than {max}: export it to a file.
    TextTooLong {
        /// The most.
        max: Bytes<u32>,
    },
    /// The format does not hold what is exported: `session.exports.offers` lists what goes with what.
    WrongFormat,
    /// No track is named, or one is not of the kind this export takes.
    WrongTrack,
    /// The project has no table at this path: `data.list` lists its tables. A grid and a file are none.
    NoTable,
    /// The table does not read: `data.describe` tells more of it.
    TableUnread,
    /// The table has more than {max} columns.
    TooWide {
        /// The most.
        max: Count<Entry, u32>,
    },
    /// No recipe of steps made this table, or its steps found no number.
    NoFindings,
}
ww_api::api_error!(ExportRefused);
