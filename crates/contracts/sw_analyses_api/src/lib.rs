//! `session.analyses`: the analyses of the tracks of the caller's session. Each runs as jobs and shows as a lane of its
//! own, a part per run placed on the track (TL-244); a spectrogram (TL-10), bursts (TL-15), a rate (TL-17), a filter
//! track (TL-263), a heat map (TL-264), an operator on a series (TL-283), an analysis script (SCR-4), a program of its
//! own (DEC-7), a packet lane (NET-7) and groups of bursts (TL-388) are its kinds.
//!
//! [AnalysesApi] is mounted in the `session` area (`sw_session_api`) and answers with its error, [SessionError].
#![cfg_attr(not(feature = "std"), no_std)]

mod burst_groups;
mod bursts;
mod filter;
mod heat_map;
mod operator;
mod packets;
mod programmed;
mod rate;
mod scripted;
mod spectrogram;

pub use burst_groups::{
    BURST_GROUP_COUNT_MAX, BURST_GROUPS_MAX, BurstGroupsInfo, BurstGroupsSettings, BurstSizes, BurstsAlike, GroupCount, GroupLeast,
    GroupReach,
};
pub use bursts::{BURSTS_MAX, BurstsInfo, BurstsSettings, CENTROID_FFT_MAX, CENTROID_FFT_MIN, Db, Thresholds};
pub use filter::{FIELD_NAMES_MAX, FIELD_PATH_MAX, FILTER_LABEL_MAX, FILTERS_MAX, FieldFilter, FilterInfo, FilterSettings};
#[cfg(feature = "std")]
pub use filter::{FieldFilterOwned, FilterInfoOwned, FilterSettingsOwned};
pub use heat_map::{HEAT_MAP_BINS_MAX, HEAT_MAP_FIELD_MAX, HEAT_MAP_LABEL_MAX, HEAT_MAPS_MAX, HeatMapInfo, HeatMapSettings};
#[cfg(feature = "std")]
pub use heat_map::{HeatMapInfoOwned, HeatMapSettingsOwned};
pub use operator::{OPERATOR_LABEL_MAX, OPERATORS_MAX, Operator, OperatorInfo, OperatorSettings, SPLIT_CHANNELS_MAX};
#[cfg(feature = "std")]
pub use operator::{OperatorInfoOwned, OperatorSettingsOwned};
pub use packets::{PACKET_LANE_FILTER_MAX, PACKET_LANE_LABEL_MAX, PACKET_LANES_MAX, PacketsInfo, PacketsSettings};
#[cfg(feature = "std")]
pub use packets::{PacketsInfoOwned, PacketsSettingsOwned};
pub use programmed::{
    PIPELINE_ID_MAX, PROGRAM_ID_MAX, PROGRAM_SETTINGS_MAX, PROGRAM_TRACKS_MAX, PROGRAM_VERSION_MAX, PROGRAMMED_MAX, ProgrammedInfo,
    ProgrammedSettings,
};
#[cfg(feature = "std")]
pub use programmed::{ProgrammedInfoOwned, ProgrammedSettingsOwned};
pub use rate::{RATES_MAX, RateInfo, RateSettings};
#[cfg(feature = "std")]
pub use rate::{RateInfoOwned, RateSettingsOwned};
pub use scripted::{SCRIPT_SETTINGS_MAX, SCRIPT_TRACKS_MAX, SCRIPTED_MAX, ScriptedInfo, ScriptedSettings};
#[cfg(feature = "std")]
pub use scripted::{ScriptedInfoOwned, ScriptedSettingsOwned};
pub use spectrogram::{SPECTROGRAMS_MAX, SpectrogramInfo, SpectrogramSettings, SpectrumEngine};

use sw_api_types::{FFT_MAX, FFT_MIN, JobId, SessionError, SpectrumWindow, TimeRange, TrackId, TrackRef};
use ww_api::prelude::*;

/// Most results `list` answers: [SPECTROGRAMS_MAX], [BURSTS_MAX], [RATES_MAX], [FILTERS_MAX], [HEAT_MAPS_MAX],
/// [OPERATORS_MAX], [SCRIPTED_MAX], [PROGRAMMED_MAX], [PACKET_LANES_MAX] and [BURST_GROUPS_MAX] together.
pub const ANALYSES_MAX: usize = 832;
const _: () = assert!(
    ANALYSES_MAX
        == SPECTROGRAMS_MAX
            + BURSTS_MAX
            + RATES_MAX
            + FILTERS_MAX
            + HEAT_MAPS_MAX
            + OPERATORS_MAX
            + SCRIPTED_MAX
            + PROGRAMMED_MAX
            + PACKET_LANES_MAX
            + BURST_GROUPS_MAX,
    "every kind's results fit"
);
/// Most presets of the settings listed.
pub const PRESETS_MAX: usize = 32;
/// Longest name of a preset, in bytes.
pub const PRESET_NAME_MAX: usize = 64;

/// Most entries `offers` answers for one track.
pub const OFFERS_MAX: usize = 256;
/// Longest id of an entry `offers` answers.
pub const OFFER_ID_MAX: usize = 96;
/// Longest label of an entry `offers` answers.
pub const OFFER_LABEL_MAX: usize = 64;
/// Longest hover text of an entry `offers` answers.
pub const OFFER_HOVER_MAX: usize = 320;
/// Longest name of a submenu an entry `offers` answers sits in.
pub const MENU_NAME_MAX: usize = 32;
/// Most submenus one entry `offers` answers sits in.
pub const OFFER_MENU_MAX: usize = 2;

/// The kind of an analysis.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum AnalysisKind {
    /// The spectrogram of a series track of numbers (TL-10): a heat-map lane.
    Spectrogram,
    /// The bursts of a series track (TL-15): an events lane, a span per burst.
    Bursts,
    /// The events of an events track counted per window (TL-17): a series lane.
    Rate,
    /// The events of an events track whose field passes a filter (TL-263): an events lane.
    Filter,
    /// The events of an events track counted per bin of a field and per window (TL-264): a heat-map lane.
    HeatMap,
    /// A series made of a series track sample by sample, such as one of its channels (TL-283): a series lane.
    Operator,
    /// What an analysis script makes of a series track (SCR-4): a lane per track it makes.
    Script,
    /// What a program of this PC makes of a track (DEC-7): a lane per track it makes.
    Program,
    /// The packets of a capture that pass a display filter (NET-7): a lane of frames.
    Packets,
    /// The bursts of a bursts lane, each with its decay and its group (TL-388): an events lane, a span per burst.
    BurstGroups,
}

/// One of the result lanes an analysis of a kind has over a track, numbered from 0 in the order they were added: a
/// track takes a spectrogram, bursts or a rate several times, each with its own settings (TL-249).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct ResultLane(pub u32);

/// An analysis to run: its kind with its settings.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum AnalysisSettings<'i> {
    /// A spectrogram of a series track of numbers.
    Spectrogram(SpectrogramSettings),
    /// The bursts of a series track.
    Bursts(BurstsSettings),
    /// The rate of an events track.
    Rate(RateSettings<'i>),
    /// A filter track of an events track.
    Filter(FilterSettings<'i>),
    /// The heat map of an events track.
    HeatMap(HeatMapSettings<'i>),
    /// An operator on a series track.
    Operator(OperatorSettings<'i>),
    /// An analysis script on a series track.
    Script(ScriptedSettings<'i>),
    /// A program on a track it reads.
    Program(ProgrammedSettings<'i>),
    /// A packet lane of a frames track.
    Packets(PacketsSettings<'i>),
    /// The decay and the groups of a bursts track.
    BurstGroups(BurstGroupsSettings),
}

/// One part of an analysis's lane, as `list` lists it: its input, its settings, its job and its output.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum AnalysisInfo<'i> {
    /// A part of a spectrogram.
    Spectrogram(SpectrogramInfo),
    /// A part of a bursts lane.
    Bursts(BurstsInfo),
    /// A part of a rate lane.
    Rate(RateInfo<'i>),
    /// A part of a filter lane.
    Filter(FilterInfo<'i>),
    /// A part of a heat-map lane.
    HeatMap(HeatMapInfo<'i>),
    /// A part of an operator's lane.
    Operator(OperatorInfo<'i>),
    /// A part of the lane of an analysis script.
    Script(ScriptedInfo<'i>),
    /// A part of the lane of a program.
    Program(ProgrammedInfo<'i>),
    /// A part of a packet lane.
    Packets(PacketsInfo<'i>),
    /// A part of a lane of grouped bursts.
    BurstGroups(BurstGroupsInfo),
}

/// A named set of an analysis's settings, from the app's settings: "Ice crackle".
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct AnalysisPreset<'i> {
    /// What the person calls it.
    pub name: MaxLen<&'i str, PRESET_NAME_MAX>,
    /// Its kind and settings.
    pub settings: AnalysisSettings<'i>,
}

/// One entry a track's lane offers to analyse: a command of the session, or a result's own setting, ticked where it
/// holds.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct AnalysisOffer<'i> {
    /// The host's name of the command, reported back when it is chosen.
    pub id: MaxLen<&'i str, OFFER_ID_MAX>,
    /// What the entry says, a verb first.
    pub label: MaxLen<&'i str, OFFER_LABEL_MAX>,
    /// What it does, shown on hover.
    pub hover: MaxLen<&'i str, OFFER_HOVER_MAX>,
    /// Why it does nothing now and what would let it; `None`: it can be chosen.
    pub off: Option<MaxLen<&'i str, OFFER_HOVER_MAX>>,
    /// The submenus it sits in, outermost first; empty: the menu itself.
    pub menu: MaxLen<RefVec<'i, MaxLen<&'i str, MENU_NAME_MAX>>, OFFER_MENU_MAX>,
    /// For a choice among others, whether it holds now: shown ticked; `None`: a command.
    pub checked: Option<bool>,
}

/// A session's results as `list` answers them, apart by kind.
#[cfg(feature = "std")]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnalysesByKind {
    /// The parts of spectrograms.
    pub spectrograms: Vec<SpectrogramInfo>,
    /// The parts of bursts lanes.
    pub bursts: Vec<BurstsInfo>,
    /// The parts of rate lanes.
    pub rates: Vec<RateInfoOwned>,
    /// The parts of filter lanes.
    pub filters: Vec<FilterInfoOwned>,
    /// The parts of heat-map lanes.
    pub heat_maps: Vec<HeatMapInfoOwned>,
    /// The parts of operators' lanes.
    pub operators: Vec<OperatorInfoOwned>,
    /// The parts of the lanes of analysis scripts.
    pub scripted: Vec<ScriptedInfoOwned>,
    /// The parts of the lanes of programs.
    pub programmed: Vec<ProgrammedInfoOwned>,
    /// The parts of packet lanes.
    pub packets: Vec<PacketsInfoOwned>,
    /// The parts of lanes of grouped bursts.
    pub burst_groups: Vec<BurstGroupsInfo>,
}

#[cfg(feature = "std")]
impl AnalysesByKind {
    /// `list` apart by kind, each in its order there; a kind this build does not know is left out.
    pub fn of(list: impl IntoIterator<Item = AnalysisInfoOwned>) -> Self {
        let mut apart = Self::default();
        for info in list {
            apart.take(info);
        }
        apart
    }

    /// Adds `info` to those of its kind.
    // spirit-level: allow(function-complexity) one list per kind, a split would scatter them
    fn take(&mut self, info: AnalysisInfoOwned) {
        match info {
            AnalysisInfoOwned::Spectrogram(info) => self.spectrograms.push(info),
            AnalysisInfoOwned::Bursts(info) => self.bursts.push(info),
            AnalysisInfoOwned::Rate(info) => self.rates.push(info),
            AnalysisInfoOwned::Filter(info) => self.filters.push(info),
            AnalysisInfoOwned::HeatMap(info) => self.heat_maps.push(info),
            AnalysisInfoOwned::Operator(info) => self.operators.push(info),
            AnalysisInfoOwned::Script(info) => self.scripted.push(info),
            AnalysisInfoOwned::Program(info) => self.programmed.push(info),
            AnalysisInfoOwned::Packets(info) => self.packets.push(info),
            AnalysisInfoOwned::BurstGroups(info) => self.burst_groups.push(info),
            AnalysisInfoOwned::Unknown(_) => {}
        }
    }
}

/// Bursts settings as the settings of an analysis to run.
#[cfg(feature = "std")]
impl From<BurstsSettings> for AnalysisSettingsOwned {
    fn from(settings: BurstsSettings) -> Self {
        Self::Bursts(settings)
    }
}

/// Spectrogram settings as the settings of an analysis to run.
#[cfg(feature = "std")]
impl From<SpectrogramSettings> for AnalysisSettingsOwned {
    fn from(settings: SpectrogramSettings) -> Self {
        Self::Spectrogram(settings)
    }
}

/// Rate settings as the settings of an analysis to run.
#[cfg(feature = "std")]
impl From<RateSettingsOwned> for AnalysisSettingsOwned {
    fn from(settings: RateSettingsOwned) -> Self {
        Self::Rate(settings)
    }
}

/// Filter settings as the settings of an analysis to run.
#[cfg(feature = "std")]
impl From<FilterSettingsOwned> for AnalysisSettingsOwned {
    fn from(settings: FilterSettingsOwned) -> Self {
        Self::Filter(settings)
    }
}

/// Heat-map settings as the settings of an analysis to run.
#[cfg(feature = "std")]
impl From<HeatMapSettingsOwned> for AnalysisSettingsOwned {
    fn from(settings: HeatMapSettingsOwned) -> Self {
        Self::HeatMap(settings)
    }
}

/// Operator settings as the settings of an analysis to run.
#[cfg(feature = "std")]
impl From<OperatorSettingsOwned> for AnalysisSettingsOwned {
    fn from(settings: OperatorSettingsOwned) -> Self {
        Self::Operator(settings)
    }
}

/// An analysis script and its settings as the settings of an analysis to run.
#[cfg(feature = "std")]
impl From<ScriptedSettingsOwned> for AnalysisSettingsOwned {
    fn from(settings: ScriptedSettingsOwned) -> Self {
        Self::Script(settings)
    }
}

/// A program and its settings as the settings of an analysis to run.
#[cfg(feature = "std")]
impl From<ProgrammedSettingsOwned> for AnalysisSettingsOwned {
    fn from(settings: ProgrammedSettingsOwned) -> Self {
        Self::Program(settings)
    }
}

/// Settings of a packet lane as the settings of an analysis to run.
#[cfg(feature = "std")]
impl From<PacketsSettingsOwned> for AnalysisSettingsOwned {
    fn from(settings: PacketsSettingsOwned) -> Self {
        Self::Packets(settings)
    }
}

/// Settings of groups of bursts as the settings of an analysis to run.
#[cfg(feature = "std")]
impl From<BurstGroupsSettings> for AnalysisSettingsOwned {
    fn from(settings: BurstGroupsSettings) -> Self {
        Self::BurstGroups(settings)
    }
}

/// The analyses of the caller's session.
#[ww_trait(local = "Analyses")]
pub trait AnalysesApi {
    /// Starts the analysis `settings` names over result lane `lane` of `track` as jobs, shown as a lane under it while
    /// it grows: a part per run placed on the track (TL-244). With the lane's settings only the parts it lacks run;
    /// other settings run every part anew. `None` starts a new lane beside those the track has (TL-249). Answers the
    /// job of `track`'s part.
    /// - A spectrogram reads a series of numbers (TL-10): a heat-map lane, a part per run over that run's span. It
    ///   follows a run still recorded to its newest sample until that ends (TL-315).
    /// - Bursts read a series track (TL-15): a span per burst with its peak, rise, energy and centroid.
    /// - A rate counts the events of an events track per window (TL-17): bursts, decoded frames, edges, log lines;
    ///   with a filter only those whose field is in its range.
    /// - A filter track holds the events of an events track whose field is in the filter's range (TL-263): CAN frames
    ///   of an ID range.
    /// - A heat map counts the events of an events track per bin of a field and per window, a heat-map lane (TL-264):
    ///   CAN frames per ID.
    /// - An operator makes a series of a series track sample by sample (TL-283): one of its channels, its sum
    ///   or product with a second track, its integral. It follows a run still recorded until that ends.
    /// - A packet lane holds the frames of a capture that pass a display filter (NET-7): the packets of one connection. A
    ///   filter that is none is refused with the place and the reason.
    /// - Groups of bursts read a bursts track and the series it was found in (TL-388): a span per burst with its decay time,
    ///   ring frequency and group. It shows once every burst is measured.
    /// - A script used as an analysis reads a series track and makes tracks of its own (SCR-4). It runs again when its
    ///   text changes or its input grows. One that came with a project waits until a person runs it once here.
    /// - A program of this PC that a person allowed reads `track` alone and makes tracks of its own (DEC-7); no other track
    ///   reaches it. Over a run still recorded it starts once that ends. One the person gave the network is sent the
    ///   track's data, so its start counts as a call that sends data out, and nothing else starts it again.
    #[effect(edit, job)]
    fn start(track: TrackRef, lane: Option<ResultLane>, settings: AnalysisSettings<'i>) -> Result<JobId, SessionError>;

    /// Starts the analysis `settings` names over span `span` of `track` alone, as jobs on a new result lane beside
    /// those the track has (TL-255): a part per run placed on the track that the span covers, each read and shown over
    /// the span only. [Self::start] on that lane keeps its span, [Self::set_span] gives it another. Answers the job of `track`'s part, else the first
    /// begun; refused with [SessionError::WrongParams] for a span that covers no run of the track.
    #[effect(edit, job)]
    fn start_span(track: TrackRef, span: TimeRange, settings: AnalysisSettings<'i>) -> Result<JobId, SessionError>;

    /// Splits series track `track` into a series track per channel (TL-283), an operator lane each, over every run
    /// placed on it, as one job per run; a run still recorded is followed until it ends. A channel that has its lane
    /// already keeps it: only what is missing is made. Answers the track of each channel over `track`'s run, in the
    /// channels' order. Refused with [SessionError::WrongParams] for a track of one channel, of more than
    /// [SPLIT_CHANNELS_MAX], or that is no series of numbers held in the project.
    #[effect(edit, job)]
    fn split(track: TrackRef) -> Result<MaxLen<RefVec<'i, TrackRef>, SPLIT_CHANNELS_MAX>, SessionError>;

    /// The session's results, a part of a lane each, at most [ANALYSES_MAX], those of an opened project among them.
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, AnalysisInfo<'i>>, ANALYSES_MAX>, SessionError>;

    /// Drops result lane `lane` of the analysis `kind` of `track`, every part: their jobs are cancelled and their lane
    /// goes; the track's other lanes of `kind` stay (TL-249). Removing the tape or a file placed on the track drops
    /// its parts too.
    #[effect(edit)]
    fn drop(track: TrackRef, kind: AnalysisKind, lane: ResultLane) -> Result<(), SessionError>;

    /// Keeps derived track `track`, a spectrogram's, bursts', rate's, filter's, heat map's, operator's or packet lane's, with the project from now
    /// on: its data is saved whatever its kind's `analysis.<kind>.save` says (TL-242). A result whose data was saved already stays so.
    ///
    /// It writes no file: the next save of the project writes the data, a Save as in a project without a file.
    #[effect(edit)]
    fn keep(track: TrackRef) -> Result<(), SessionError>;

    /// What `track`'s lane offers to analyse: its own settings, Compute again, the entries of its span (the
    /// selection is the session view's) and Remove where it already holds a result, and the
    /// Analyse and Operators submenus' entries where it is a series or an events track. The same entries a window's lane
    /// menu offers (AI-1).
    #[effect(read)]
    fn offers(track: TrackId) -> Result<MaxLen<RefVec<'i, AnalysisOffer<'i>>, OFFERS_MAX>, SessionError>;

    /// The named presets of the analyses' settings, from the app's settings (`bursts.presets`), at most [PRESETS_MAX].
    #[effect(read)]
    fn presets() -> Result<MaxLen<RefVec<'i, AnalysisPreset<'i>>, PRESETS_MAX>, SessionError>;

    /// Computes the stale result lane of derived track `track` again as jobs, with the settings it has, over what its
    /// input holds now (TL-330): the stale results it reads first, each result that reads one of them after. Answers
    /// the job of `track`'s part, or of what that part reads where it begins once that holds something. A result shows
    /// until its new one does; one whose new one is refused stays, and its job says why. Refused with the reason when
    /// nothing it reads changed, its input is still recorded, gone, empty or under another run, its job runs, or no
    /// analysis of this version computed it.
    #[effect(edit, job)]
    fn recompute(track: TrackId) -> Result<JobId, SessionError>;

    /// Lets the result lane of derived track `track` cover `span` alone from now on, or its whole track with none
    /// (TL-361), computed anew as jobs with the settings it has. The lane keeps its track and its place, and shows what
    /// it held until the new result does; to undo it, give the span it had. Answers the job of its first part. Refused
    /// with the reason when it covers that already, the span covers no run of the track, or no analysis of this version
    /// computed it.
    #[effect(edit, job)]
    fn set_span(track: TrackId, span: Option<TimeRange>) -> Result<JobId, SessionError>;

    /// Adds series track `second` to series track `track` (TL-283): a track of its own under `track`, over every run
    /// placed on it, that follows a recording. `second` is read at the times of `track`, straight between its samples;
    /// where it has a gap or does not reach, the result has a gap. Answers the new track, or the one that does this
    /// already. Refused with the reason for tracks of two quantities or two clocks, of 2 channels and 3, or that are no
    /// series of real numbers held in the project.
    #[effect(edit, job)]
    fn sum(track: TrackRef, second: TrackId) -> Result<TrackRef, SessionError>;

    /// Takes series track `second` from series track `track` (TL-283), read and refused as [Self::sum] says.
    #[effect(edit, job)]
    fn difference(track: TrackRef, second: TrackId) -> Result<TrackRef, SessionError>;

    /// Multiplies series track `track` by series track `second` (TL-283), read as [Self::sum] says; any two units go
    /// together: volts and amperes give watts.
    #[effect(edit, job)]
    fn product(track: TrackRef, second: TrackId) -> Result<TrackRef, SessionError>;

    /// Divides series track `track` by series track `second` (TL-283), read as [Self::sum] says: volts and amperes give
    /// ohms. Where `second` is 0 the result has a gap.
    #[effect(edit, job)]
    fn ratio(track: TrackRef, second: TrackId) -> Result<TrackRef, SessionError>;

    /// Multiplies each value of series track `track` by `factor` and adds `offset`, in the track's unit (TL-283).
    /// Answers the new track, or the one that does this already.
    #[effect(edit, job)]
    fn scale(track: TrackRef, factor: f64, offset: f64) -> Result<TrackRef, SessionError>;

    /// Makes a track of the values of series track `track` without their sign (TL-283).
    #[effect(edit, job)]
    fn absolute(track: TrackRef) -> Result<TrackRef, SessionError>;

    /// Makes a track of the change of series track `track` per second (TL-283), from each sample to the next, in its
    /// unit by seconds. The first sample and the first after a gap have none.
    #[effect(edit, job)]
    fn derivative(track: TrackRef) -> Result<TrackRef, SessionError>;

    /// Makes a track of the running integral of series track `track` over time (TL-283), in its unit times seconds:
    /// amperes give coulombs. It is 0 at the first sample and starts at 0 anew after each gap.
    #[effect(edit, job)]
    fn integral(track: TrackRef) -> Result<TrackRef, SessionError>;
}

/// `Analyses`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::AnalysesApi, local_trait = "Analyses");
}
#[cfg(feature = "local")]
pub use local::{Analyses, AnalysesDyn};
