//! The way to the panel of a recorded track for the app: the buses of a log that was read, and the panel brought to the front
//! or opened.

use crate::CAN_BUS;
use sw_api::Caller;
use sw_api::sw_api_types::{RunId, TrackRef, WidgetSourceOwned};
use sw_api::sw_layouts_api::Layouts as _;
use sw_capture::Captures;
use ww_api::prelude::MaxLen;

/// The frames of one bus in a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedBus {
    /// The track that holds them.
    pub track: TrackRef,
    /// The name of the bus in the log, such as `can0`; empty where it says none.
    pub name: String,
}

/// The buses whose frames `run` of the store of `captures` holds.
///
/// # Errors
///
/// Why the run was not read, in words.
pub fn buses_of(captures: &Captures, run: RunId) -> Result<Vec<RecordedBus>, String> {
    let tracks = sw_jobs::can::tracks_of(captures.store(), run).map_err(|error| error.to_string())?;
    let bus = |track: TrackRef| {
        let source = sw_decode::source_of_track(captures, track.run, track.track).map_err(|error| error.to_string())?;
        let name = source.map(|source| sw_panels::shown(source.path.as_str())).unwrap_or_default();
        Ok(RecordedBus { track, name })
    };
    tracks.into_iter().map(bus).collect()
}

/// Brings the CAN panel of `track` to the front, else opens one, in the session of `api`.
///
/// # Errors
///
/// Why there is no panel, in words.
pub async fn show_on(api: &Caller, track: TrackRef) -> Result<(), String> {
    let (cx, source) = (api.cx(), WidgetSourceOwned::Track(track));
    let open = api.layouts().widgets(&cx).await.map_err(|error| error.to_string())?.into_inner();
    let there = open
        .into_iter()
        .find(|widget| widget.kind.as_str() == CAN_BUS && widget.source.as_ref() == Some(&source));
    if let Some(there) = there {
        return api.layouts().reveal(&cx, there).await.map_err(|error| error.to_string());
    }
    let kind = MaxLen::new(CAN_BUS.to_owned()).map_err(|error| error.to_string())?;
    let opened = api.layouts().open_widget(&cx, kind, Some(source), None, None, None).await;
    opened.map(drop).map_err(|error| error.to_string())
}
