//! Chart commands: a chart of numbers from its description, for a report or an answer (AI-43).
//!
//! [ChartsApi] is the `charts` area of the command API root (`sw_api`). A description is a JSON object: the kind of the
//! chart, its inputs with their units, its looks, where the numbers come from. `kinds` and `describe` tell what one may
//! say. A chart needs no window and changes no project.
//!
//! `open`, `set` and `tiles` are for charts of recorded tracks, which the app shows beside the timeline (TL-375).
#![cfg_attr(not(feature = "std"), no_std)]

mod tiles;

use sw_capture_api::JsonText;
use sw_layouts_api::WidgetPlace;
pub use tiles::OpenedChart;
#[cfg(feature = "std")]
pub use tiles::OpenedChartOwned;
use ww_api::prelude::*;

/// Most kinds of charts listed.
pub const CHART_KINDS_MAX: usize = 256;
/// Longest name of a kind or a group of kinds, in bytes.
pub const CHART_KIND_MAX: usize = 64;
/// Longest text on what a kind is for, in bytes.
pub const CHART_ABOUT_MAX: usize = 256;
/// Longest name of the field that is wrong, in bytes.
pub const CHART_FIELD_MAX: usize = 256;
/// Longest text that says why there is no chart, in bytes.
pub const CHART_WHY_MAX: usize = 1024;
/// Longest path of a chart's file, in bytes.
pub const CHART_PATH_MAX: usize = 1024;

/// Commands that draw charts.
#[ww_trait(local = "Charts")]
pub trait ChartsApi {
    /// The kinds of charts and the question each answers.
    #[effect(read)]
    fn kinds() -> Result<MaxLen<RefVec<'i, ChartKind<'i>>, CHART_KINDS_MAX>, ChartError<'i>>;

    /// What the description of a chart of `kind` may say: its fields with their units and defaults, and an example.
    #[effect(read)]
    fn describe(kind: MaxLen<&'i str, CHART_KIND_MAX>) -> Result<JsonText<'i>, ChartError<'i>>;

    /// What is read from the numbers of a chart, without drawing it: `read` has values such as margins, peaks and a fit,
    /// `assumed` what the description left open, `caption` what to put under it.
    #[effect(read)]
    fn read(chart: JsonText<'i>) -> Result<JsonText<'i>, ChartError<'i>>;

    /// Draws a chart to the file `path`: .svg, .pdf or .png, without an extension an SVG. An agent's file lies in the
    /// projects folder. A file already there is not replaced. Answers as `read`, with the whole `path`.
    #[effect(persist)]
    fn draw(chart: JsonText<'i>, path: MaxLen<&'i str, CHART_PATH_MAX>) -> Result<JsonText<'i>, ChartError<'i>>;

    /// Opens a chart in the app. One of recorded tracks names a kind, `message_ladder`, `answer_times` or `bus_load`, its
    /// settings in `input`, and in `tracks` what it reads: `from`, a list of tracks, and `span`, nanoseconds of the
    /// session. One of a table of the project has `data.table`, its path, and opens above the rows of that table. Without a `place` an agent that runs in a tile gets it beside that tile, any other caller as a tab.
    #[effect(edit)]
    fn open(chart: JsonText<'i>, place: Option<WidgetPlace>) -> Result<OpenedChart<'i>, ChartError<'i>>;

    /// Has the open chart `number` show `chart`, all of it anew: `tiles` tells what it shows now. A chart of a table stays
    /// one of that table.
    #[effect(edit)]
    fn set(number: u32, chart: JsonText<'i>) -> Result<(), ChartError<'i>>;

    /// The open charts of the project: `tiles`, each with its `number`, its `chart` and the `problem` that leaves it
    /// without one. For one `number` also `read`, the values read from it; `null` while it is being computed.
    #[effect(read)]
    fn tiles(number: Option<u32>) -> Result<JsonText<'i>, ChartError<'i>>;
}

/// A kind of chart.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ChartKind<'i> {
    /// Its name, the `kind` of a description.
    pub name: MaxLen<&'i str, CHART_KIND_MAX>,
    /// The field of use it belongs to.
    pub group: MaxLen<&'i str, CHART_KIND_MAX>,
    /// The question it answers.
    pub about: MaxLen<&'i str, CHART_ABOUT_MAX>,
}

/// Why there is no chart.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum ChartError<'i> {
    /// No kind has that name: `charts.kinds` lists them.
    UnknownKind,
    /// The description makes no chart.
    NotAChart {
        /// The field at fault, as `input.curves[2].y`, entries from 0; empty for the whole of it.
        field: MaxLen<&'i str, CHART_FIELD_MAX>,
        /// Why, in a sentence. It may quote the description and the files it names.
        why: MaxLen<&'i str, CHART_WHY_MAX>,
    },
    /// The picture cannot be made in this format or size.
    NotDrawn {
        /// Why, in a sentence.
        why: MaxLen<&'i str, CHART_WHY_MAX>,
    },
    /// The file's extension is not .svg, .pdf or .png.
    UnknownFormat,
    /// The path is not one the caller may write.
    PathRefused,
    /// The file was not written: it is there already, or the disk refused it.
    NotWritten,
    /// What was read does not fit an answer: give fewer curves or groups.
    TooLong,
    /// As many charts as the app makes at once are being made: ask again.
    Busy,
    /// No chart of that number is open for the project: `charts.tiles` lists them.
    NotOpen,
    /// The chart did not open.
    NotOpened {
        /// Why, in a sentence.
        why: MaxLen<&'i str, CHART_WHY_MAX>,
    },
}
ww_api::api_error!(ChartError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(ChartErrorOwned);

// By hand until shrink_wrap's MaxLen has Display (P2401#15dec-1455b); then the derive's `display` writes it.
#[cfg(feature = "std")]
impl core::fmt::Display for ChartErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let told = match self {
            Self::NotAChart { field, why } if field.is_empty() => return write!(f, "no chart: {}", **why),
            Self::NotAChart { field, why } => return write!(f, "no chart: {}: {}", **field, **why),
            Self::NotDrawn { why } => return write!(f, "not drawn: {}", **why),
            Self::NotOpened { why } => return write!(f, "the chart did not open: {}", **why),
            other => other.words(),
        };
        f.write_str(told)
    }
}

#[cfg(feature = "std")]
impl ChartErrorOwned {
    /// What a reason that holds nothing else says.
    const fn words(&self) -> &'static str {
        match self {
            Self::UnknownKind => "no kind of chart has that name: charts.kinds lists them",
            Self::UnknownFormat => "a chart is written as .svg, .pdf or .png",
            Self::PathRefused => "the path is not one the caller may write",
            Self::NotWritten => "the file was not written: it is there already, or the disk refused it",
            Self::TooLong => "what was read does not fit an answer: give fewer curves or groups",
            Self::Busy => "the app makes other charts now: ask again",
            Self::NotOpen => "no chart of that number is open: charts.tiles lists them",
            _ => "no chart, for a reason this program does not know",
        }
    }
}

/// `Charts`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::ChartsApi, local_trait = "Charts");
}
#[cfg(feature = "local")]
pub use local::{Charts, ChartsDyn};
