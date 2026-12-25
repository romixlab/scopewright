//! A filter on a numeric field of events (TL-17, TL-263): the field's path and the range it passes in. A rate counts
//! the events that pass; a filter track holds them.

use crate::JobId;
use sw_api_types::{TimeRange, TrackRef};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Event;

/// Longest path of a filter's field, in bytes.
pub const FIELD_PATH_MAX: usize = 128;
/// Most names of a filter's field path.
pub const FIELD_NAMES_MAX: usize = 16;

/// A numeric field of the input's events and the range it passes in: a burst's peak over 0.01 of full scale.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct FieldFilter<'i> {
    /// The field's name, as `capture.items` shows it and `capture.fields` lists it, its parts joined by dots: `peak`,
    /// `header.length`; of an item a script wrote, a name the script gave. An item without it does not pass. A field of a quantity
    /// type is read in its unit without a prefix: a burst's peak as a ratio of full scale, its rise in seconds.
    pub field: MaxLen<&'i str, FIELD_PATH_MAX>,
    /// An event passes only when its field is over this; `None`: no lower bound.
    pub above: Option<f64>,
    /// An event passes only when its field is under this; `None`: no upper bound.
    pub below: Option<f64>,
}

#[cfg(feature = "std")]
impl FieldFilterOwned {
    /// Why the filter is refused; `None` when it is taken.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        filter_refused(&self.field, [self.above, self.below])
    }
}

/// Why a filter on `field` with bounds `[above, below]` is refused.
fn filter_refused(field: &str, bounds: [Option<f64>; 2]) -> Option<&'static str> {
    if bounds.iter().all(Option::is_none) || bounds.iter().flatten().any(|b| !b.is_finite()) {
        return Some("the filter has a finite bound, at least one");
    }
    if let [Some(above), Some(below)] = bounds
        && below <= above
    {
        return Some("the filter's upper bound is over its lower one");
    }
    path_refused(field)
}

/// Why the path of a field, a filter's or a heat map's, is refused.
pub(crate) fn path_refused(field: &str) -> Option<&'static str> {
    let names = field.split('.');
    (names.clone().count() > FIELD_NAMES_MAX || names.clone().any(str::is_empty)).then_some("the field is 1 to 16 names joined by dots")
}

/// Most filter results a session keeps: a part per run of each filter lane (TL-244).
pub const FILTERS_MAX: usize = 64;
/// Longest label of a filter track, in bytes.
pub const FILTER_LABEL_MAX: usize = 64;

/// How a filter track is made (TL-263): the events of its input whose field passes the filter, as they are.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct FilterSettings<'i> {
    /// The field and the range its events pass in: a CAN frame's `frame.id.Standard` from 0x100 to 0x10F.
    pub filter: FieldFilter<'i>,
    /// The track's label, its lane's title: "IDs 0x100-0x10F". `None`: the input's label and "filtered".
    pub label: Option<MaxLen<&'i str, FILTER_LABEL_MAX>>,
}

#[cfg(feature = "std")]
impl FilterSettingsOwned {
    /// Why the settings are refused; `None` when they are taken. The field is checked against the input's events when
    /// the filter begins.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        if self.label.as_ref().is_some_and(|l| l.is_empty()) {
            return Some("the label is empty");
        }
        self.filter.refused()
    }
}

/// A filter track the session made: its input, its settings and the job that fills it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct FilterInfo<'i> {
    /// The events track it filters.
    pub input: TrackRef,
    /// Which of the filter result lanes of `input`'s track it is a part of (TL-249).
    pub lane: crate::ResultLane,
    /// What it passes.
    pub settings: FilterSettings<'i>,
    /// The job that fills it: `session.jobs.one` tells how far it got. `None` for a result found again in an opened
    /// project.
    pub job: Option<JobId>,
    /// Events written so far: those of the input that passed.
    pub events: Count<Event, u64>,
    /// The span of session time it reads alone, a span analysis's (TL-255): its lane covers that span and no more.
    /// `None` for one over every run whole.
    pub span: Option<TimeRange>,
    /// Its events track, of the input's item type, added with the result's run. Its `tape` is the result's own run,
    /// which `session.tapes.list` does not list.
    pub output: TrackRef,
}
