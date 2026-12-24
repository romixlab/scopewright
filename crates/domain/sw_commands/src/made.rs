//! `capture.create_tracks`, `append` and `finish`: tracks filled by a script or an agent (SCR-1).

use crate::process::Process;
use crate::unbuilt::refused_unbuilt;
use std::sync::Arc;
use sw_api_types::{TapeRun, TrackRef};
use sw_capture_api::{Appended, CaptureError, MADE_TRACKS_MAX, MadeItemOwned, NewTracksOwned};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// What these commands answer.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// What brings values and moments of the caller's own in today.
const TODAY: Option<&str> = Some(
    "write sampled values as a WAV file into the app's sounds folder and open it with `session.tapes.open_file`; name \
     moments and spans with `view.mark`.",
);

/// Makes `tracks` on a run of their own.
pub(crate) fn create(
    _process: &Arc<Process>,
    _cx: &CallContext,
    _tracks: &NewTracksOwned,
) -> Reply<MaxLen<Vec<TrackRef>, MADE_TRACKS_MAX>> {
    // TODO(SCR-1): the run, its tracks and who may fill them
    refused_unbuilt!("capture.create_tracks", TODAY)
}

/// Appends `items` to `track`.
pub(crate) fn append(_process: &Arc<Process>, _cx: &CallContext, _track: TrackRef, _items: &[MadeItemOwned]) -> Reply<Appended> {
    // TODO(SCR-1): the values in the track's unit, in order
    refused_unbuilt!("capture.append", TODAY)
}

/// Ends the run `run` of made tracks.
pub(crate) fn finish(_process: &Arc<Process>, _cx: &CallContext, _run: TapeRun) -> Reply<()> {
    // TODO(SCR-1): the end of the run
    refused_unbuilt!("capture.finish", TODAY)
}
