//! The eventfull producers the analyses run over a track of the store: each writes its result as a run of its own.
//!
//! [bursts] finds the bursts of a series track; [operator] makes a series of a series track sample by sample, such as one
//! of its channels; [computed] makes one of the values of one or two, such as their product; [follow] runs a producer over an events track: the rate ([rate]), the
//! events whose field passes a filter ([filter]), the packets that pass a display filter ([packets]) and their counts per bin of a field ([heat_map]). [burst_groups] runs over the bursts found and the series they lie in. `sw_jobs` runs them
//! as a session's jobs, the start page's demo runs them in a store of its own. [recorded] finds a result again in a
//! project opened later. [edge] says how far a result still written is complete. [series] says what a series track
//! holds, for every analysis that reads one.

pub mod burst_groups;
pub mod bursts;
pub mod computed;
pub mod edge;
pub mod filter;
pub mod follow;
pub mod heat_map;
pub mod operator;
pub mod packets;
pub mod rate;
pub mod recorded;
pub mod series;
mod shown;

// The settings of the packet lanes, of the groups of bursts and of the computed series, which their runs keep, defined in those runs: SOURCE_BUNDLE is made from this crate
// when it compiles.
ww_api::source_bundle!();

use eventfull_core::{ClockSpan, RunId, TrackId};
use eventfull_store::{Aborted, Store, StoreError};

/// A result found in a project: the input it read, the settings `P` it ran with, and its output track and how many
/// items it holds there (windows of a rate, bursts, samples of an operator).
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
