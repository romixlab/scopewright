//! The rate of an events track (TL-17): its settings and what `session.analyses.list` lists of it.
//!
//! Window `k` spans `[k * step, k * step + window)` of the input's clock from its tick 0; its sample, at its start, is
//! the number of the input's events that start in it and pass the filter. Any events track is an input: bursts,
//! decoded frames, edges, log lines.

#[cfg(feature = "std")]
use crate::FieldFilterOwned;
use crate::{FieldFilter, JobId};
use sw_api_types::{TimeRange, TrackRef};
use ww_api::prelude::*;
use ww_si::units::Sample;
use ww_si::{Count, Nanos};

/// Most rate results a session keeps: a part per run of each analysed lane (TL-244).
pub const RATES_MAX: usize = 64;
/// Why a window of `window` a `step` apart is refused.
pub(crate) fn windows_refused(window: Nanos<u64>, step: Nanos<u64>) -> Option<&'static str> {
    (window.get() == 0 || step.get() == 0).then_some("the window and the step are over 0")
}

/// How the rate of an events track is counted.
///
/// While the track still grows, a window is counted once its events are stored for good, so the result ends some
/// windows before the track does. The end of the recording, or of the script that fills the track, counts the rest.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RateSettings<'i> {
    /// The width of a window.
    pub window: Nanos<u64>,
    /// From a window's start to the next one's: the period of the result's series. Windows overlap when `window` is
    /// over it, and leave events between them uncounted when it is under.
    pub step: Nanos<u64>,
    /// Only the events whose field passes are counted; `None`: every event.
    pub filter: Option<FieldFilter<'i>>,
}

impl RateSettings<'_> {
    /// The settings a new result starts with: every event, in windows of 1 s a second apart.
    pub const DEFAULT: Self = Self::every(Nanos::new(1_000_000_000), Nanos::new(1_000_000_000));

    /// Every event, in windows of `window` a `step` apart.
    #[must_use]
    pub const fn every(window: Nanos<u64>, step: Nanos<u64>) -> Self {
        Self { window, step, filter: None }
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
        windows_refused(self.window, self.step).or_else(|| self.filter.as_ref().and_then(FieldFilterOwned::refused))
    }
}

/// The rate of an events track the session counted: its input, its settings and the job that counts it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RateInfo<'i> {
    /// The events track it counts.
    pub input: TrackRef,
    /// Which of the rate result lanes of `input`'s track it is a part of (TL-249).
    pub lane: crate::ResultLane,
    /// How it is counted.
    pub settings: RateSettings<'i>,
    /// The job that counts it: `session.jobs.one` tells how far it got. `None` for a result found again in an opened
    /// project.
    pub job: Option<JobId>,
    /// Windows written so far: samples of its series.
    pub windows: Count<Sample, u64>,
    /// The span of session time it reads alone, a span analysis's (TL-255): its lane covers that span and no more.
    /// `None` for one over every run whole.
    pub span: Option<TimeRange>,
    /// Its series track, a count per window, added with the first window. Its `tape` is the result's own run, which
    /// `session.tapes.list` does not list.
    pub output: TrackRef,
}
