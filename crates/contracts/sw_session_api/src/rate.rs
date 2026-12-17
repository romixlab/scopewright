//! The rate of an events track (TL-17): its settings and what `session.rates` lists.
//!
//! Window `k` spans `[k * step, k * step + window)` of the input's clock from its tick 0; its sample, at its start, is
//! the number of the input's events that start in it and pass the filter. Any events track is an input: bursts,
//! decoded frames, edges, log lines.

use crate::JobId;
use sw_api_types::TrackRef;
use ww_api::prelude::*;
use ww_si::units::Sample;
use ww_si::{Count, Nanos};

/// Most rate results a session keeps: one per input track.
pub const RATES_MAX: usize = 16;
/// Longest path of a filter's field, in bytes.
pub const FIELD_PATH_MAX: usize = 128;
/// Most names of a filter's field path.
pub const FIELD_NAMES_MAX: usize = 16;

/// A numeric field of the input's events and the range it passes in: a burst's peak over 0.01 of full scale.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RateFilter<'i> {
    /// The field's path from the event's type, its names joined by dots: `peak`, `header.length`. A field of a
    /// quantity type is read in its unit without a prefix: a burst's peak as a ratio of full scale, its rise in seconds.
    pub field: MaxLen<&'i str, FIELD_PATH_MAX>,
    /// An event passes only when its field is over this; `None`: no lower bound.
    pub above: Option<f64>,
    /// An event passes only when its field is under this; `None`: no upper bound.
    pub below: Option<f64>,
}

impl RateFilter<'_> {
    /// Why the filter is refused; `None` when it is taken.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        filter_refused(&self.field, [self.above, self.below])
    }
}

#[cfg(feature = "std")]
impl RateFilterOwned {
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
    let names = field.split('.');
    if names.clone().count() > FIELD_NAMES_MAX || names.clone().any(str::is_empty) {
        return Some("the filter's field is 1 to 16 names joined by dots");
    }
    None
}

/// Why a window of `window` a `step` apart is refused.
fn windows_refused(window: Nanos<u64>, step: Nanos<u64>) -> Option<&'static str> {
    (window.get() == 0 || step.get() == 0).then_some("the window and the step are over 0")
}

/// How the rate of an events track is counted.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RateSettings<'i> {
    /// The width of a window.
    pub window: Nanos<u64>,
    /// From a window's start to the next one's: the period of the result's series. Windows overlap when `window` is
    /// over it, and leave events between them uncounted when it is under.
    pub step: Nanos<u64>,
    /// Only the events whose field passes are counted; `None`: every event.
    pub filter: Option<RateFilter<'i>>,
}

impl RateSettings<'_> {
    /// The settings a new result starts with: every event, in windows of 1 s a second apart.
    pub const DEFAULT: Self = Self::every(Nanos::new(1_000_000_000), Nanos::new(1_000_000_000));

    /// Every event, in windows of `window` a `step` apart.
    #[must_use]
    pub const fn every(window: Nanos<u64>, step: Nanos<u64>) -> Self {
        Self { window, step, filter: None }
    }

    /// Why the settings are refused; `None` when they are taken. The window and the step are checked against the
    /// input's clock when the rate begins.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        windows_refused(self.window, self.step).or_else(|| self.filter.as_ref().and_then(RateFilter::refused))
    }
}

#[cfg(feature = "std")]
impl RateSettingsOwned {
    /// The settings a new result starts with: every event, in windows of 1 s a second apart.
    pub const DEFAULT: Self = Self::every(Nanos::new(1_000_000_000), Nanos::new(1_000_000_000));

    /// Every event, in windows of `window` a `step` apart.
    #[must_use]
    pub const fn every(window: Nanos<u64>, step: Nanos<u64>) -> Self {
        Self { window, step, filter: None }
    }

    /// Why the settings are refused; `None` when they are taken. The window and the step are checked against the
    /// input's clock when the rate begins.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        windows_refused(self.window, self.step).or_else(|| self.filter.as_ref().and_then(RateFilterOwned::refused))
    }
}

/// The rate of an events track the session counted: its input, its settings and the job that counts it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RateInfo<'i> {
    /// The events track it counts.
    pub input: TrackRef,
    /// How it is counted.
    pub settings: RateSettings<'i>,
    /// The job that counts it: `session.job` tells how far it got. `None` for a result found again in an opened
    /// project.
    pub job: Option<JobId>,
    /// Windows written so far: samples of its series.
    pub windows: Count<Sample, u64>,
    /// Its series track, a count per window, added with the first window. Its `tape` is the result's own run, which
    /// `session.tapes` does not list.
    pub output: TrackRef,
}
