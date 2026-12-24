//! What a lane is called where the timeline's own head does not say it.

use sw_api_types::TrackId;
use sw_capture::Captures;
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::eventfull_store::{Catalogue, Store};

/// The name on the head of the lane of `track`, else its number.
pub(crate) fn lane_name(captures: &Captures, track: TrackId) -> String {
    captures.lane_name(track).unwrap_or_else(|| number(track))
}

/// [lane_name] for who holds `store` alone: reads all its lanes. The analyses need it, which the web build has not.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn lane_name_in(store: &Store, track: TrackId) -> String {
    let mut lanes = Catalogue::new();
    let read = lanes.refresh(store, &[]).is_ok();
    let named = lanes.tracks().get(track).filter(|_| read);
    named.map_or_else(|| number(track), |lane| lane.display.clone())
}

fn number(track: TrackId) -> String {
    format!("track {:#x}", track.0)
}
