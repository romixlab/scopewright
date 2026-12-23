//! `capture.create_tracks`, `append` and `finish`: tracks filled by a script or an agent (SCR-1).

use crate::process::Process;
use std::sync::Arc;
use sw_api_types::{TapeRun, TrackRef};
use sw_capture_api::{Appended, CaptureError, MADE_TRACKS_MAX, MadeItemOwned, NewTracksOwned};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What these commands answer.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// Makes `tracks` on a run of their own.
pub(crate) fn create(
    _process: &Arc<Process>,
    _cx: &CallContext,
    _tracks: &NewTracksOwned,
) -> Reply<MaxLen<Vec<TrackRef>, MADE_TRACKS_MAX>> {
    // TODO(SCR-1): the run, its tracks and who may fill them
    Err(Error::unimplemented("capture.create_tracks").into())
}

/// Appends `items` to `track`.
pub(crate) fn append(_process: &Arc<Process>, _cx: &CallContext, _track: TrackRef, _items: &[MadeItemOwned]) -> Reply<Appended> {
    // TODO(SCR-1): the values in the track's unit, in order
    Err(Error::unimplemented("capture.append").into())
}

/// Ends the run `run` of made tracks.
pub(crate) fn finish(_process: &Arc<Process>, _cx: &CallContext, _run: TapeRun) -> Reply<()> {
    // TODO(SCR-1): the end of the run
    Err(Error::unimplemented("capture.finish").into())
}
