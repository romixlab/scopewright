//! The bursts of a series track (TL-15): their settings, the named presets of them, and what `session.bursts` lists.
//!
//! A burst starts where every criterion set holds its `on`: the envelope's level over full scale, and the envelope
//! over the background (the short-term to long-term average ratio). It ends where one falls under its `off` and
//! stays there for the gap, so one crack is one burst.

use crate::JobId;
use sw_api_types::TrackRef;
use ww_api::prelude::*;
use ww_si::exact_units::prefix::Deci;
use ww_si::exact_units::units::Decibel;
use ww_si::units::{Event, Sample};
use ww_si::{Count, Fixed, Micros};

/// Most bursts results a session keeps: a part per run of each analysed lane (TL-244).
pub const BURSTS_MAX: usize = 64;
/// Most presets of the settings listed.
pub const PRESETS_MAX: usize = 32;
/// Longest name of a preset, in bytes.
pub const PRESET_NAME_MAX: usize = 64;
/// Fewest points of the frames a burst's centroid is found over.
pub const CENTROID_FFT_MIN: Count<Sample, u32> = Count::new(16);
/// Most points of the frames a burst's centroid is found over.
pub const CENTROID_FFT_MAX: Count<Sample, u32> = Count::new(65_536);

/// A level or a ratio in tenths of a decibel.
pub type Db = Fixed<Decibel, Deci, i16>;

/// A criterion's two thresholds: a burst starts where its value reaches `on` and may end where it falls under `off`.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct Thresholds {
    /// The value a burst starts at, at least.
    pub on: Db,
    /// The value under which a burst ends, at most `on`.
    pub off: Db,
}

impl Thresholds {
    /// `on` and `off` in whole decibels.
    #[must_use]
    pub const fn db(on: i16, off: i16) -> Self {
        Self {
            on: Db::new(on.saturating_mul(10)),
            off: Db::new(off.saturating_mul(10)),
        }
    }
}

/// How the bursts of a series track are found.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct BurstsSettings {
    /// The input's channel read, from 0.
    pub channel: u32,
    /// The time constant of the envelope, the short-term mean square.
    pub short: Micros<u32>,
    /// The time constant of the background, the long-term mean square; no burst starts for this long after the input
    /// starts.
    pub long: Micros<u32>,
    /// The envelope's level over full scale; `None`: no level criterion.
    pub level: Option<Thresholds>,
    /// The envelope over the background, a power ratio; `None`: no ratio criterion.
    pub ratio: Option<Thresholds>,
    /// How long a criterion stays under its `off` before a burst ends: the shortest gap between two bursts.
    pub gap: Micros<u32>,
    /// The longest burst: one this long is cut there.
    pub longest: Micros<u32>,
    /// Points of the frames a burst's spectral centroid is found over, a power of two from [CENTROID_FFT_MIN] to
    /// [CENTROID_FFT_MAX].
    pub fft: Count<Sample, u32>,
}

impl BurstsSettings {
    /// The settings a new result starts with: cracks and clicks in sound. An envelope over 250 us and a background
    /// over 500 ms; a burst from -70 dBFS and 12 dB over the background, ended under -76 dBFS or 6 dB over it; a gap
    /// of 5 ms, bursts of at most 1 s, centroid frames of 256 points, channel 0.
    pub const DEFAULT: Self = Self {
        channel: 0,
        short: Micros::new(250),
        long: Micros::new(500_000),
        level: Some(Thresholds::db(-70, -76)),
        ratio: Some(Thresholds::db(12, 6)),
        gap: Micros::new(5_000),
        longest: Micros::new(1_000_000),
        fft: Count::new(256),
    };

    /// Why the settings are refused; `None` when they are taken. Times are checked against the input's rate when the
    /// bursts begin.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        self.criteria_refused().or_else(|| self.times_refused())
    }

    /// Why the criteria are refused: none set, or one that ends over where it starts.
    fn criteria_refused(&self) -> Option<&'static str> {
        if self.level.is_none() && self.ratio.is_none() {
            return Some("a level or a ratio criterion, at least one");
        }
        if [self.level, self.ratio].iter().flatten().any(|t| t.off.get() > t.on.get()) {
            return Some("a criterion ends at or under where it starts");
        }
        None
    }

    /// Why the windows, the gap, the longest burst or the centroid's frames are refused.
    fn times_refused(&self) -> Option<&'static str> {
        if self.short.get() == 0 || self.short.get() >= self.long.get() {
            return Some("the envelope's time constant is above 0 and under the background's");
        }
        if self.gap.get() == 0 || self.longest.get() <= self.gap.get() {
            return Some("the gap is above 0 and under the longest burst");
        }
        let fft = self.fft.get();
        if !fft.is_power_of_two() || fft < CENTROID_FFT_MIN.get() || fft > CENTROID_FFT_MAX.get() {
            return Some("the centroid's frames are a power of two from 16 to 65536 points");
        }
        None
    }
}

/// A named set of the settings, from the app's settings: "Ice crackle".
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct BurstsPreset<'i> {
    /// What the person calls it.
    pub name: MaxLen<&'i str, PRESET_NAME_MAX>,
    /// Its settings.
    pub settings: BurstsSettings,
}

/// The bursts of a series track the session found: its input, its settings and the job that finds them.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct BurstsInfo {
    /// The series track they are of.
    pub input: TrackRef,
    /// How they are found.
    pub settings: BurstsSettings,
    /// The job that finds them: `session.jobs.one` tells how far it got. `None` for a result found again in an opened
    /// project.
    pub job: Option<JobId>,
    /// Bursts found so far.
    pub found: Count<Event, u64>,
    /// Its events track, a span per burst. Its `tape` is the result's own run, which `session.tapes.list` does not
    /// list.
    pub output: TrackRef,
}
