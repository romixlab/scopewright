//! `view.show_target` (TL-379): a moment, a stretch or a device shown as a click on a link to it does.

use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{LookupError, SourceRefOwned, TargetOwned, TrackRef};
use sw_layout_commands::panel_lanes;
use sw_links::LinkHost as _;
use sw_session::{Mover, View};
use sw_session_host::calls::invalid;
use sw_view_api::ViewError;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// Selects and shows `target` of the caller's session, as `by`, as a click on a link to it does.
///
/// # Errors
///
/// [ViewError::NotRecorded] for a moment or a stretch of a track of the project that holds nothing then.
pub(crate) fn show_target(process: &Process, cx: &CallContext, by: Mover, target: &TargetOwned) -> Result<(), CallError<ViewError>> {
    let session = process.session(cx)?;
    if let TargetOwned::Source(source) = target {
        return show_source(process, cx, (&session, by), source);
    }
    if let TargetOwned::Range(range) | TargetOwned::Stretch { range, .. } = target
        && range.end < range.start
    {
        return Err(invalid(0, "the range ends before it starts"));
    }
    if let TargetOwned::Stretch { track, range } = target
        && is_known(&session, *track)
    {
        let holds = panel_lanes::holds(&*session, track.track, *range);
        if !holds.map_err(|error| Error::internal(error.to_string()))? {
            return Err(CallError::Api(ViewError::NotRecorded));
        }
    }
    sw_links::show_target(process, session.id, by, target)
}

/// Opens the view of the device of `source`, or brings the open one to the front, as `by`.
fn show_source(
    process: &Process,
    cx: &CallContext,
    (session, by): (&Session, Mover),
    source: &SourceRefOwned,
) -> Result<(), CallError<ViewError>> {
    if !process.knows_role(source.role.0.as_str()) {
        return Err(CallError::Api(ViewError::Lookup { lookup: LookupError::UnknownSource }));
    }
    // It moves what the person sees: the same leave as a selection, which stays as it is.
    let may = |view: &mut View| view.select(by, view.get().selection.clone());
    session.change_view(may).map_err(CallError::Api)?;
    process.open_device(cx, source.role.clone())
}

/// Whether `track` is one of a run on the tapes of `session`. The look-up of the target says what another one lacks, and
/// finds those of a compared project.
fn is_known(session: &Session, track: TrackRef) -> bool {
    let tapes = session.tapes();
    let store = Arc::clone(tapes.captures().store());
    let is_own = tapes.run(track.run).is_some();
    drop(tapes);
    is_own && store.described(track.run).is_ok_and(|run| run.track_by_id(track.track).is_some())
}
