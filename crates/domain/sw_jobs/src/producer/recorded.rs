//! What the results of the eventfull producers (rate, bursts) share: the record a run keeps of its input and
//! settings, and how a result prints.

use core::fmt;
use eventfull_core::{RunId, TrackId};
use eventfull_store::Store;
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;

/// The input and the settings run `run` of `store` records; `None` for a run of a producer other than `producer`,
/// or a record this version does not read.
pub(crate) fn input_of<S: DeserializeShrinkWrapOwned>(store: &Store, run: RunId, producer: &str) -> Option<((RunId, TrackId), S)> {
    let record = store.run_record(run).ok()?;
    if record.producer.id != producer {
        return None;
    }
    let settings = S::from_ww_bytes_owned(&record.settings?.value).ok()?;
    let read = record.inputs.first()?;
    let identity = read.tracks.first()?;
    Some(((read.run, identity.identity.id()), settings))
}

/// Prints a result named `name` by its input, its run and its track.
pub(crate) fn debug(f: &mut fmt::Formatter<'_>, name: &str, (input, run, track): (TrackId, RunId, TrackId)) -> fmt::Result {
    f.debug_struct(name)
        .field("input", &input)
        .field("run", &run)
        .field("track", &track)
        .finish_non_exhaustive()
}
