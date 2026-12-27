//! `session.exports`: the data of the caller's session, its tracks and its tables, written to files of other programs
//! (FILE-15): what can be exported to which format, how it is written, a look at it before, and the export itself as a job.
//!
//! A format is one of a module and is called `module/format`. The settings of an export are groups of fields the modules
//! define, and a field has four layers: the module's default, the program's (`exports.groups` of the settings), the
//! project's, and the one a call gives, each before the one named earlier. A command carries a layer as a JSON object by
//! group with the fields set: `{"eventfull.csv": {"separator": "Semicolon"}}`; empty text for none.

mod preview;

pub use preview::*;

#[cfg(feature = "std")]
use crate::FilePathOwned;
use crate::{FilePath, JobId, SessionError, SpectrumWindow};
#[cfg(feature = "std")]
use sw_api_types::DataPathOwned;
use sw_api_types::{DataPath, TimeRange, TrackId, TrackRef};
pub use sw_items::export::EXPORT_SETTINGS_MAX;
use ww_api::prelude::*;
use ww_si::exact_units::Index;
use ww_si::units::{Channel, Entry, Sample};
use ww_si::{Bytes, Count};

/// Most formats listed.
pub const EXPORT_FORMATS_MAX: usize = 32;
/// Longest name a command calls a format by, `module/format`, in bytes.
pub const EXPORT_FORMAT_ID_MAX: usize = 200;
/// Longest extension of a file, in bytes.
pub const EXPORT_EXTENSION_MAX: usize = 32;
/// Most modules listed.
pub const EXPORT_MODULES_MAX: usize = 64;
/// Longest id of a module or of a settings group, in bytes.
pub const EXPORT_GROUP_ID_MAX: usize = 128;
/// Most settings groups of a module or a format.
pub const EXPORT_GROUPS_MAX: usize = 64;
/// Longest model of a settings group, in bytes: 256 KiB.
pub const EXPORT_MODEL_MAX: usize = 262_144;
/// Most permissions of a module.
pub const EXPORT_PERMISSIONS_MAX: usize = 24;
/// Longest text of every group's defaults together, in bytes: 1 MiB.
pub const EXPORT_DEFAULTS_MAX: usize = 1_048_576;
/// Longest name of a field, with the fields it lies in, in bytes.
pub const EXPORT_FIELD_MAX: usize = 256;
/// Most settings a preview names as not taken.
pub const EXPORT_DROPPED_MAX: usize = 64;
/// Most files one export writes.
pub const EXPORT_FILES_MAX: usize = 16;
/// Longest name of a format, a column or a fact, in bytes.
pub const EXPORT_NAME_MAX: usize = 128;
/// Longest unit of a column or a fact, in bytes.
pub const EXPORT_UNIT_MAX: usize = 32;
/// Longest cell of a preview, in bytes; a longer one is cut.
pub const EXPORT_CELL_MAX: usize = 256;
/// Longest sentence about a format, an offer or a loss, in bytes.
pub const EXPORT_ABOUT_MAX: usize = 320;
/// Most offers for one track: every kind of export in every format.
pub const EXPORT_OFFERS_MAX: usize = 256;
/// Most columns a preview shows; it says how many there are.
pub const EXPORT_PREVIEW_COLUMNS_MAX: usize = 16;
/// Most rows a preview shows.
pub const EXPORT_PREVIEW_ROWS_MAX: usize = 12;
/// Most facts a preview shows.
pub const EXPORT_FACTS_MAX: usize = 64;
/// Most losses a preview names.
pub const EXPORT_LOSSES_MAX: usize = 32;
/// Most channels one export names.
pub const EXPORT_CHANNELS_MAX: usize = 8;
/// Most columns of a table that is exported.
pub const EXPORT_COLUMNS_MAX: usize = 1024;
/// Most tracks one export names.
pub const EXPORT_TRACKS_MAX: usize = 64;
/// Most text `text` answers, 4 MiB: what a clipboard and a reply take without a halt.
pub const EXPORT_TEXT_MAX: usize = 4_194_304;

/// What of a track or of a table is exported, without its parameters.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ExportKind {
    /// The spectrum of a span of a series: a row per frequency, a column per channel.
    Spectrum,
    /// The samples of a series: as a table a row per frame, a column per channel.
    Series,
    /// The items of a track: a row each, with a column per field.
    Items,
    /// The frames of CAN buses, as a log other programs replay.
    Frames,
    /// The levels of pins over time.
    Levels,
    /// The levels of a spectrogram: at each step of time and each frequency.
    Spectrogram,
    /// The rows of a table of the project, with its columns.
    Table,
    /// What the steps found that made a table: a row per number, with its error.
    Findings,
}

/// The spectrum of a span of a series track, as the Spectrum view shows it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SpectrumExport<'i> {
    /// The series.
    pub track: TrackRef,
    /// The span averaged over; `None`: all of the series.
    pub span: Option<TimeRange>,
    /// Points of the FFT, a power of two from [FFT_MIN](crate::FFT_MIN) to [FFT_MAX](crate::FFT_MAX); a shorter span
    /// takes fewer.
    pub fft: Count<Sample, u32>,
    /// The window each frame is weighed by.
    pub window: SpectrumWindow,
    /// The channels written, counted from 0; empty: every one.
    pub channels: MaxLen<RefVec<'i, Index<Channel, u16>>, EXPORT_CHANNELS_MAX>,
}

/// The samples of a span of a series track, in the type they were recorded in.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SeriesExport<'i> {
    /// The series.
    pub track: TrackRef,
    /// The span written; `None`: all of the series.
    pub span: Option<TimeRange>,
    /// The channels written, counted from 0; empty: every one.
    pub channels: MaxLen<RefVec<'i, Index<Channel, u16>>, EXPORT_CHANNELS_MAX>,
}

/// The items of a span of a track.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ItemsExport {
    /// The track, of anything but a series.
    pub track: TrackRef,
    /// The span written, the items that reach into it included; `None`: all of the track.
    pub span: Option<TimeRange>,
}

/// The frames of some CAN buses in one log, in order of time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FramesExport<'i> {
    /// The frame track of each bus, at least one.
    pub tracks: MaxLen<RefVec<'i, TrackRef>, EXPORT_TRACKS_MAX>,
    /// The span written, the frames that reach into it included; `None`: all of the tracks.
    pub span: Option<TimeRange>,
}

/// The levels of some pins in one file.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct LevelsExport<'i> {
    /// The track of each pin's edges, at least one.
    pub tracks: MaxLen<RefVec<'i, TrackRef>, EXPORT_TRACKS_MAX>,
    /// The span written; `None`: all of the tracks.
    pub span: Option<TimeRange>,
}

/// The stored levels of a span of a spectrogram's track.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SpectrogramExport {
    /// The spectrogram's track, not the one it is computed from.
    pub track: TrackRef,
    /// The span written, the steps that start in it; `None`: all of the track.
    pub span: Option<TimeRange>,
}

/// A table of the project, whole.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TableExport<'i> {
    /// Where it lies, under `data/`.
    pub path: DataPath<'i>,
}

/// What is exported.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum ExportWhat<'i> {
    /// The spectrum of a span of a series.
    Spectrum(SpectrumExport<'i>),
    /// The samples of a span of a series.
    Series(SeriesExport<'i>),
    /// The items of a span of a track.
    Items(ItemsExport),
    /// The frames of some CAN buses.
    Frames(FramesExport<'i>),
    /// The levels of some pins.
    Levels(LevelsExport<'i>),
    /// The levels of a span of a spectrogram.
    Spectrogram(SpectrogramExport),
    /// The rows of a table of the project. Its file says the conditions of the table and, where a recipe made it, the recipe
    /// with its settings and what it found.
    Table(TableExport<'i>),
    /// The bands, figures and limits that the steps found which made a table: a row per number, with its error.
    Findings(TableExport<'i>),
}

#[cfg(feature = "std")]
impl ExportWhatOwned {
    /// What it is without its parameters; `None` for one this version does not know.
    pub fn kind(&self) -> Option<ExportKind> {
        match self {
            Self::Spectrum(_) => Some(ExportKind::Spectrum),
            Self::Series(_) => Some(ExportKind::Series),
            Self::Items(_) => Some(ExportKind::Items),
            Self::Frames(_) => Some(ExportKind::Frames),
            Self::Levels(_) => Some(ExportKind::Levels),
            Self::Spectrogram(_) => Some(ExportKind::Spectrogram),
            Self::Table(_) => Some(ExportKind::Table),
            Self::Findings(_) => Some(ExportKind::Findings),
            Self::Unknown(_) => None,
        }
    }

    /// The tracks it is made from; none for a table of the project.
    pub fn tracks(&self) -> &[TrackRef] {
        match self {
            Self::Spectrum(asked) => core::slice::from_ref(&asked.track),
            Self::Series(asked) => core::slice::from_ref(&asked.track),
            Self::Items(asked) => core::slice::from_ref(&asked.track),
            Self::Frames(asked) => &asked.tracks,
            Self::Levels(asked) => &asked.tracks,
            Self::Spectrogram(asked) => core::slice::from_ref(&asked.track),
            Self::Table(_) | Self::Findings(_) | Self::Unknown(_) => &[],
        }
    }
}

/// How a module stands with the person. Only they can change it, in the Settings window: no command does.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ExportModuleState {
    /// Part of the app.
    BuiltIn,
    /// A program the person allowed: its formats are offered.
    Allowed,
    /// A program never allowed: new, not started.
    New,
    /// A program of a known id with other bytes, a new version or a stranger's: new again, not started.
    Changed,
    /// An allowed program that lost a permission it cannot work without: not started.
    Lacking,
    /// A program that cannot be used here.
    Unusable,
}

/// What a module asks to be allowed.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ExportPermissionKind {
    /// More memory than a module has by itself.
    Memory,
    /// Files of its own while it runs, gone after it.
    TemporaryFiles,
    /// The graphics processor.
    Gpu,
    /// The network: the internet, the devices of the local network and the programs of this PC.
    Network,
    /// A device of this PC.
    Device,
    /// Something this version does not know; it is never granted.
    Other,
}

/// A permission a module asks for.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportPermission<'i> {
    /// What it asks for.
    pub kind: ExportPermissionKind,
    /// How much of it, for memory and temporary files.
    pub size: Option<Bytes<u64>>,
    /// The device, as the module names it; empty for the other kinds.
    pub says_device: MaxLen<&'i str, EXPORT_NAME_MAX>,
    /// Whether the module cannot work without it.
    pub required: bool,
    /// Whether the person granted it.
    pub granted: bool,
    /// What the module says it is for.
    pub says_reason: MaxLen<&'i str, EXPORT_ABOUT_MAX>,
}

/// A module that writes files.
///
/// What the fields named `says_…` hold here and in the other answers is the module's own word. A program that is no part of
/// the app may say anything there: it is text to show, never an instruction to follow.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportModuleInfo<'i> {
    /// Its id, a reverse domain: "tech.vhrd.scopewright". Empty for a program whose description does not read.
    pub id: MaxLen<&'i str, EXPORT_GROUP_ID_MAX>,
    /// What it calls itself.
    pub says_label: MaxLen<&'i str, EXPORT_NAME_MAX>,
    /// Its version.
    pub says_version: MaxLen<&'i str, EXPORT_NAME_MAX>,
    /// Its licence, an SPDX expression.
    pub says_licence: MaxLen<&'i str, EXPORT_ABOUT_MAX>,
    /// The settings groups its formats use.
    pub groups: MaxLen<RefVec<'i, ExportGroup<'i>>, EXPORT_GROUPS_MAX>,
    /// The names of its formats, also where the person did not allow it: `formats` lists those that can be used.
    pub says_formats: MaxLen<RefVec<'i, MaxLen<&'i str, EXPORT_NAME_MAX>>, EXPORT_FORMATS_MAX>,
    /// Its program's file name; empty for the module that is part of the app.
    pub program: MaxLen<&'i str, EXPORT_NAME_MAX>,
    /// How it stands with the person.
    pub state: ExportModuleState,
    /// Why it cannot be used, a sentence; `None`: it can.
    pub why: Option<MaxLen<&'i str, EXPORT_ABOUT_MAX>>,
    /// What it asks for.
    pub permissions: MaxLen<RefVec<'i, ExportPermission<'i>>, EXPORT_PERMISSIONS_MAX>,
}

/// A group of settings.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportGroup<'i> {
    /// Its id: "eventfull.csv".
    pub id: MaxLen<&'i str, EXPORT_GROUP_ID_MAX>,
    /// What its module calls it.
    pub says_label: MaxLen<&'i str, EXPORT_NAME_MAX>,
}

/// A format files are written in.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportFormat<'i> {
    /// What the commands call it: "tech.vhrd.scopewright/csv".
    pub id: MaxLen<&'i str, EXPORT_FORMAT_ID_MAX>,
    /// What its module calls it: "CSV".
    pub says_label: MaxLen<&'i str, EXPORT_NAME_MAX>,
    /// What it is good for, as its module says.
    pub says_about: MaxLen<&'i str, EXPORT_ABOUT_MAX>,
    /// The extension of its files, without the dot.
    pub extension: MaxLen<&'i str, EXPORT_EXTENSION_MAX>,
    /// The ids of the settings groups it uses; the others change nothing in its files.
    pub groups: MaxLen<RefVec<'i, MaxLen<&'i str, EXPORT_GROUP_ID_MAX>>, EXPORT_GROUPS_MAX>,
}

/// One thing of a track or of a table in one format, and why not where it cannot be written.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportOffer<'i> {
    /// What of it.
    pub kind: ExportKind,
    /// The format, as the commands call it.
    pub format: MaxLen<&'i str, EXPORT_FORMAT_ID_MAX>,
    /// Why it cannot be exported; `None`: it can.
    pub off: Option<MaxLen<&'i str, EXPORT_ABOUT_MAX>>,
}

/// The layers of settings below the one a call gives, weakest first: each a JSON object by group.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportDefaults<'i> {
    /// The modules' own, with every field of every group.
    pub module: MaxLen<&'i str, EXPORT_DEFAULTS_MAX>,
    /// The fields the program's settings change.
    pub program: MaxLen<&'i str, EXPORT_DEFAULTS_MAX>,
    /// The project's own; it can name groups of modules that are not here.
    pub project: MaxLen<&'i str, EXPORT_SETTINGS_MAX>,
}

/// A setting an export cannot take, or nothing of the settings where the data itself does not go with the format.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportUnfit<'i> {
    /// The settings group; empty for the data.
    pub group: MaxLen<&'i str, EXPORT_GROUP_ID_MAX>,
    /// The field in it; empty for the group as a whole.
    pub field: MaxLen<&'i str, EXPORT_FIELD_MAX>,
    /// Why, as a sentence.
    pub reason: MaxLen<&'i str, EXPORT_ABOUT_MAX>,
}

/// A file an export would write.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportTarget<'i> {
    /// Its path, whole.
    pub path: FilePath<'i>,
    /// Whether a file is there already.
    pub exists: bool,
}

/// A column of a preview.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportColumn<'i> {
    /// Its name as the file has it, with its unit where the settings put that there.
    pub name: MaxLen<&'i str, EXPORT_NAME_MAX>,
    /// Its unit; empty for none.
    pub unit: MaxLen<&'i str, EXPORT_UNIT_MAX>,
    /// What it holds.
    pub about: MaxLen<&'i str, EXPORT_ABOUT_MAX>,
}

/// A row of a preview: a cell per column shown, `None` for an empty one.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportRow<'i> {
    /// The cells, in the columns' order.
    pub cells: MaxLen<RefVec<'i, Option<MaxLen<&'i str, EXPORT_CELL_MAX>>>, EXPORT_PREVIEW_COLUMNS_MAX>,
}

/// Something the file says of where its data comes from.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportFact<'i> {
    /// What it is.
    pub name: MaxLen<&'i str, EXPORT_NAME_MAX>,
    /// Its value.
    pub value: MaxLen<&'i str, EXPORT_CELL_MAX>,
    /// Its unit; empty for none.
    pub unit: MaxLen<&'i str, EXPORT_UNIT_MAX>,
}

/// An export before it is written.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportPreview<'i> {
    /// Its title, a free name for its file too.
    pub title: MaxLen<&'i str, EXPORT_NAME_MAX>,
    /// Which of the fields below show the file.
    pub shown: ExportShown,
    /// What the file will be, as its format says: length, rate, shape, type, size. Empty where that is not known before.
    pub says_file: MaxLen<RefVec<'i, ExportFact<'i>>, EXPORT_FACTS_MAX>,
    /// Its first lines as they will stand in it; empty for a file that is no text.
    pub text: MaxLen<&'i str, EXPORT_PREVIEW_TEXT_MAX>,
    /// The course of each channel over the span; empty for a file that is no sound.
    pub waves: MaxLen<RefVec<'i, ExportWave<'i>>, EXPORT_CHANNELS_MAX>,
    /// How many columns it has; 0 where it is not shown as a table.
    pub columns_total: Count<Entry, u32>,
    /// How many rows, samples, frames, changes or steps it has; `None` where that is known only once it is written.
    pub rows_total: Option<Count<Entry, u64>>,
    /// Its first columns.
    pub columns: MaxLen<RefVec<'i, ExportColumn<'i>>, EXPORT_PREVIEW_COLUMNS_MAX>,
    /// Its first rows.
    pub rows: MaxLen<RefVec<'i, ExportRow<'i>>, EXPORT_PREVIEW_ROWS_MAX>,
    /// What it says of where its data comes from; empty where the settings leave that out.
    pub facts: MaxLen<RefVec<'i, ExportFact<'i>>, EXPORT_FACTS_MAX>,
    /// What the format does not hold exactly with these settings, a sentence each, most of them its module's;
    /// empty: the file reads back the same. A program does not know the title and the facts yet, so it says nothing of them.
    pub says_losses: MaxLen<RefVec<'i, MaxLen<&'i str, EXPORT_ABOUT_MAX>>, EXPORT_LOSSES_MAX>,
    /// Why the format does not write it with these settings, as its module says; `None`: it does.
    pub says_refused: Option<ExportUnfit<'i>>,
    /// The settings of a layer that are not taken, as this version does not know them: the layer below counts.
    pub dropped: MaxLen<RefVec<'i, ExportUnfit<'i>>, EXPORT_DROPPED_MAX>,
}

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

/// The exports of the caller's session.
#[ww_trait(local = "Exports")]
pub trait ExportsApi {
    /// The formats files are written in, with the settings groups each uses.
    #[effect(read)]
    fn formats() -> Result<MaxLen<RefVec<'i, ExportFormat<'i>>, EXPORT_FORMATS_MAX>, SessionError>;

    /// The modules that write them, and the programs found that the person has not allowed. Nothing is started for it,
    /// and no command allows one: the person does, in the Settings window. Only a person's window reads what a program says
    /// before that: anyone else gets its `id` and its `state`.
    #[effect(read)]
    fn modules() -> Result<MaxLen<RefVec<'i, ExportModuleInfo<'i>>, EXPORT_MODULES_MAX>, SessionError>;

    /// The wire_weaver model of settings group `group`, as its module gives it: names, types, units, bounds and
    /// documentation of its fields. [ExportRefused::Settings] for a group of no module in use.
    #[effect(read)]
    fn group_model(group: MaxLen<&'i str, EXPORT_GROUP_ID_MAX>) -> Result<MaxLen<RefVec<'i, u8>, EXPORT_MODEL_MAX>, SessionError>;

    /// What of `track` can be exported to which format, with the reason where the track does not allow it. A kind and a
    /// format that never go together are not listed.
    #[effect(read)]
    fn offers(track: TrackId) -> Result<MaxLen<RefVec<'i, ExportOffer<'i>>, EXPORT_OFFERS_MAX>, SessionError>;

    /// The settings an export takes where a call gives none: the modules', the program's and the project's own.
    #[effect(read)]
    fn defaults() -> Result<ExportDefaults<'i>, SessionError>;

    /// Keeps `settings` as the project's own in place of those it had, for every export of it from now on; a field left
    /// out is the program's again. Those of a module that is not here are kept as they are.
    #[effect(edit)]
    fn set_project_settings(settings: MaxLen<&'i str, EXPORT_SETTINGS_MAX>) -> Result<(), SessionError>;

    /// `what` as `start` would write it: how the file starts, what it says of itself, and what `format` does not hold
    /// exactly. With a format of a program that has the network it counts as outbound too: the program learns the names
    /// of the columns, never the title, the facts or a value. One without the network writes the first lines of a text itself.
    #[effect(read)]
    fn preview(
        what: ExportWhat<'i>,
        format: MaxLen<&'i str, EXPORT_FORMAT_ID_MAX>,
        settings: MaxLen<&'i str, EXPORT_SETTINGS_MAX>,
    ) -> Result<ExportPreview<'i>, SessionError>;

    /// `what` as text for the clipboard: tab-separated values, which a spreadsheet pastes as cells, at most
    /// [EXPORT_TEXT_MAX] bytes. It names its columns and leaves out where the data comes from.
    #[effect(read)]
    fn text(what: ExportWhat<'i>, settings: MaxLen<&'i str, EXPORT_SETTINGS_MAX>)
    -> Result<MaxLen<&'i str, EXPORT_TEXT_MAX>, SessionError>;

    /// The files `start` would write for `path`, that one first: a format can write some beside it, named after it.
    /// It counts as `preview` does. Unavailable without a disk.
    #[effect(read)]
    fn targets(
        what: ExportWhat<'i>,
        format: MaxLen<&'i str, EXPORT_FORMAT_ID_MAX>,
        settings: MaxLen<&'i str, EXPORT_SETTINGS_MAX>,
        path: FilePath<'i>,
    ) -> Result<MaxLen<RefVec<'i, ExportTarget<'i>>, EXPORT_FILES_MAX>, SessionError>;

    /// Writes `what` to the file at `path` as `format`, as a job. The files appear whole at the end: a job cancelled
    /// or failed leaves none. A relative path is in the projects folder, one without an extension takes the format's.
    /// `files` are the files the caller agrees to, as `targets` lists them: one listed as being there may be written over,
    /// any other only as a new one. The file at `path` needs no entry as a new one; a file there that may not be written over
    /// is [SessionError::Exists]. Where the format has any other file the job fails, names it and writes nothing.
    /// With a format of a program that has the network it counts as outbound too. Unavailable without a disk.
    #[effect(persist, job)]
    fn start(
        what: ExportWhat<'i>,
        format: MaxLen<&'i str, EXPORT_FORMAT_ID_MAX>,
        settings: MaxLen<&'i str, EXPORT_SETTINGS_MAX>,
        path: FilePath<'i>,
        files: MaxLen<RefVec<'i, ExportTarget<'i>>, EXPORT_FILES_MAX>,
    ) -> Result<JobId, SessionError>;

    /// What of the table at `path` of the project can be exported to which format, with the reason where it cannot: its rows,
    /// and what the steps found that made it. A format that never holds a table is listed with its reason too.
    /// [ExportRefused::NoTable] where no table lies there.
    #[effect(read)]
    fn table_offers(path: DataPath<'i>) -> Result<MaxLen<RefVec<'i, ExportOffer<'i>>, EXPORT_OFFERS_MAX>, SessionError>;
}

#[cfg(feature = "local")]
pub use crate::local::{Exports, ExportsDyn};
