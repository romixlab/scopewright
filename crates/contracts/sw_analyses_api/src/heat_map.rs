//! The heat map of an events track (TL-264): its events counted per bin of a numeric field and per window, as a grid
//! the timeline draws as a heat-map lane. CAN frames per ID over time are one.
//!
//! Window `k` spans `[k * step, k * step + window)` of the input's clock from its tick 0, as a rate's; bin `j` holds the
//! field's values from `origin + j * width` up to the next bin's, in units of `10^pow10`.

use crate::{FIELD_PATH_MAX, JobId, rate::windows_refused};
use sw_api_types::{TimeRange, TrackRef};
use ww_api::prelude::*;
use ww_si::exact_units::Magnitude;
use ww_si::units::{Row, Step};
use ww_si::{Count, Nanos};

/// Most heat-map results a session keeps: a part per run of each heat-map lane (TL-244).
pub const HEAT_MAPS_MAX: usize = 64;
/// Most bins of a heat map: its rows.
pub const HEAT_MAP_BINS_MAX: u32 = 1 << 16;
/// Longest path of a heat map's field, in bytes: it names the axis of its rows.
pub const HEAT_MAP_FIELD_MAX: usize = 64;
/// Longest label of a heat-map track, in bytes.
pub const HEAT_MAP_LABEL_MAX: usize = 64;
const _: () = assert!(HEAT_MAP_FIELD_MAX <= FIELD_PATH_MAX, "a heat map's field is a filter's field path");

/// How the heat map of an events track is counted.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct HeatMapSettings<'i> {
    /// The width of a window.
    pub window: Nanos<u64>,
    /// From a window's start to the next one's: the period of the result's grid.
    pub step: Nanos<u64>,
    /// The field's name, as `capture.items` shows it and `capture.fields` lists it, its parts joined by dots, as a
    /// filter's: `frame.id.Standard`, `peak`. An item without it is not counted.
    pub field: MaxLen<&'i str, HEAT_MAP_FIELD_MAX>,
    /// The first bin's low edge, in units of `10^pow10`.
    pub origin: i64,
    /// The width of a bin, in units of `10^pow10`: 1 and up.
    pub width: u64,
    /// The bins, the heat map's rows: 1 to [HEAT_MAP_BINS_MAX].
    pub bins: Count<Row, u32>,
    /// The power of ten a unit of `origin` and `width` is worth in the field's value, -64 to 63: 0 for whole numbers,
    /// -2 for hundredths.
    pub pow10: i8,
    /// The track's label, its lane's title: "Frames per ID". `None`: the input's label, the field and "heat map".
    pub label: Option<MaxLen<&'i str, HEAT_MAP_LABEL_MAX>>,
    /// Whether its lane draws the lowest bin on top, as a list of identifiers reads, rather than at the bottom, as a
    /// quantity rises (TL-266). The lane takes it as it first shows; its menu turns it after that.
    pub low_end_on_top: bool,
}

#[cfg(feature = "std")]
impl HeatMapSettingsOwned {
    /// Why the settings are refused; `None` when they are taken. The window, the step and the field are checked against
    /// the input when the heat map begins.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        if self.label.as_ref().is_some_and(|l| l.is_empty()) {
            return Some("the label is empty");
        }
        let bins = self.bins.get();
        if bins == 0 || bins > HEAT_MAP_BINS_MAX || self.width == 0 {
            return Some("a heat map has 1 to 65536 bins, each over 0 wide");
        }
        if Magnitude::checked_pow10(self.pow10).is_none() {
            return Some("the bins' power of ten is -64 to 63");
        }
        windows_refused(self.window, self.step).or_else(|| crate::filter::path_refused(&self.field))
    }
}

/// A heat map the session made: its input, its settings and the job that fills it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct HeatMapInfo<'i> {
    /// The events track it counts.
    pub input: TrackRef,
    /// Which of the heat map result lanes of `input`'s track it is a part of (TL-249).
    pub lane: crate::ResultLane,
    /// How it counts.
    pub settings: HeatMapSettings<'i>,
    /// The job that fills it: `session.jobs.one` tells how far it got. `None` for a result found again in an opened
    /// project.
    pub job: Option<JobId>,
    /// Time steps of its grid written so far: the windows counted.
    pub steps: Count<Step, u64>,
    /// The span of session time it reads alone, a span analysis's (TL-255): its lane covers that span and no more.
    /// `None` for one over every run whole.
    pub span: Option<TimeRange>,
    /// Its grid track, added with the result's run. Its `tape` is the result's own run, which `session.tapes.list` does
    /// not list.
    pub output: TrackRef,
}
