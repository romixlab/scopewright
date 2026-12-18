//! The eventfull producers the analyses run over a track of the store: each writes its result as a run of its own.

pub mod bursts;
pub mod rate;
pub(crate) mod recorded;

use eventfull_core::{ClockSpan, RunId, TrackId};
use eventfull_store::{Aborted, Store, StoreError};

/// Shows result run `run` over its track `track` of `store`: over `range` of the timeline, the span of its input on a
/// lane of several runs (TL-244), or over all of it when `None`.
///
/// # Errors
///
/// [StoreError] when the store refuses the put.
pub(crate) fn show(store: &Store, (run, track): (RunId, TrackId), range: Option<ClockSpan>) -> Result<(), StoreError> {
    store.put(run, &[track], range, Aborted::Refuse).map(drop)
}
