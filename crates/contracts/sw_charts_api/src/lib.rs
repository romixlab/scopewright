//! Chart commands: a chart of numbers from its description, for a report or an answer (AI-43).
//!
//! [ChartsApi] is the `charts` area of the command API root (`sw_api`). A description is a JSON object: the kind of the
//! chart, its inputs with their units, its looks, where the numbers come from. `kinds` and `describe` tell what one may
//! say. A chart needs no window and changes no project.
#![cfg_attr(not(feature = "std"), no_std)]

use sw_capture_api::JsonText;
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
}
ww_api::api_error!(ChartError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(ChartErrorOwned);

// By hand until shrink_wrap's MaxLen has Display (P2401#15dec-1455b); then the derive's `display` writes it.
#[cfg(feature = "std")]
impl core::fmt::Display for ChartErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::UnknownKind => f.write_str("no kind of chart has that name: charts.kinds lists them"),
            Self::NotAChart { field, why } if field.is_empty() => write!(f, "no chart: {}", **why),
            Self::NotAChart { field, why } => write!(f, "no chart: {}: {}", **field, **why),
            Self::NotDrawn { why } => write!(f, "not drawn: {}", **why),
            Self::UnknownFormat => f.write_str("a chart is written as .svg, .pdf or .png"),
            Self::PathRefused => f.write_str("the path is not one the caller may write"),
            Self::NotWritten => f.write_str("the file was not written: it is there already, or the disk refused it"),
            Self::TooLong => f.write_str("what was read does not fit an answer: give fewer curves or groups"),
            Self::Busy => f.write_str("the app makes other charts now: ask again"),
            Self::Unknown(_) => f.write_str("no chart, for a reason this program does not know"),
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
