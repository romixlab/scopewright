//! The eventfull producers the analyses run over a track of the store: each writes its result as a run of its own.

pub mod bursts;
pub mod filter;
pub mod follow;
pub mod heat_map;
pub mod rate;
pub(crate) mod recorded;

use eventfull_core::{ClockSpan, RunId, TrackId};
use eventfull_store::{Aborted, Store, StoreError};

/// A result found in a project: the input it read, the settings `P` it ran with, and its output track and how many
/// items it holds there (windows of a rate, bursts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recorded<P> {
    /// The input's run and track.
    pub input: (RunId, TrackId),
    /// The settings it ran with.
    pub settings: P,
    /// Its output track.
    pub track: TrackId,
    /// Items it holds on its output track.
    pub written: u64,
}

/// Shows result run `run` over its track `track` of `store`: over `range` of the timeline, the span of its input on a
/// lane of several runs (TL-244), or over all of it when `None`.
///
/// # Errors
///
/// [StoreError] when the store refuses the put.
pub(crate) fn show(store: &Store, (run, track): (RunId, TrackId), range: Option<ClockSpan>) -> Result<(), StoreError> {
    store.put(run, &[track], range, Aborted::Refuse).map(drop)
}
