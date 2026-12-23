//! What an analysis script reads and makes.

use sw_api_types::SessionTime;
use sw_items::script::ScriptItemOwned;
use ww_si::Count;
use ww_si::units::Sample;

/// Most tracks one analysis makes.
pub const TRACKS_MAX: usize = 32;
/// Most values or items on one of them.
pub const MADE_MAX: usize = 1_000_000;

/// A span of a series in four numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    /// The least value.
    pub min: f64,
    /// The greatest value.
    pub max: f64,
    /// The mean over the time.
    pub mean: f64,
    /// The samples in the span.
    pub count: Count<Sample, u64>,
}

/// A crossing of a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    /// When.
    pub at: SessionTime,
    /// Whether the value went up.
    pub rising: bool,
}

/// The series an analysis reads. Each function works over a whole span, so a script loops over spans, not samples.
pub trait Samples: Send + Sync {
    /// From the first sample to the last; `None` for an empty series.
    fn span(&self) -> Option<(SessionTime, SessionTime)>;

    /// The symbol of its unit: `V`.
    fn unit(&self) -> &str;

    /// The series from `from` up to `to`; `None` without a sample there.
    fn stats(&self, from: SessionTime, to: SessionTime) -> Option<Stats>;

    /// At most `max` crossings of `level` from `from` up to `to`, in time order.
    fn edges(&self, from: SessionTime, to: SessionTime, level: f64, max: usize) -> Vec<Edge>;
}

/// What a made track holds.
#[derive(Debug, Clone, PartialEq)]
pub enum MadeData {
    /// Values over time.
    Series {
        /// The symbol of their unit.
        unit: String,
        /// The values, in time order.
        points: Vec<(SessionTime, f64)>,
    },
    /// Items, each with its start and end, in time order.
    Items(Vec<((SessionTime, SessionTime), ScriptItemOwned)>),
}

/// A track an analysis made.
#[derive(Debug, Clone, PartialEq)]
pub struct MadeTrack {
    /// Its name.
    pub name: String,
    /// What it holds.
    pub data: MadeData,
}
