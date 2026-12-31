//! Which tracks are cameras.

use eventfull_core::{ItemsOwned, PACKET_PATH};
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::{RunRefused, Store, StoreError};
use ww_tape::TrackDefOwned;

/// The crate that defines a packet.
pub(crate) const PACKET_CRATE: &str = "eventfull_core";

/// Whether the items of `track` are compressed packets, as a camera records them.
///
/// It reads the definition of the track alone. A packet track of sound passes too: what may not be seen is told by this, and
/// one too many is blank rather than one too few.
///
/// # Errors
///
/// The store's.
pub fn is_camera(store: &Store, track: TrackRef) -> Result<bool, StoreError> {
    let described = store.described(track.run)?;
    Ok(described.track_by_id(track.track).is_some_and(holds_packets))
}

/// Whether the bytes of `track` may be a camera's: [is_camera], or a run that does not read, of which nobody can say what it
/// holds. A run that is not there holds none.
pub fn may_be_camera(store: &Store, track: TrackRef) -> bool {
    match is_camera(store, track) {
        Ok(is_camera) => is_camera,
        Err(StoreError::Runs(RunRefused::NotFound { .. })) => false,
        Err(_unreadable) => true,
    }
}

/// Whether a run that the lane of `track` shows is a camera's. A run that does not read counts as one: nobody can say what it
/// shows.
pub fn is_camera_lane(store: &Store, track: TrackId) -> bool {
    let layers = store.all_layers();
    let runs = layers.get(&track).into_iter().flatten().map(|layer| layer.run);
    runs.into_iter().any(|run| is_camera(store, TrackRef { run, track }).unwrap_or(true))
}

fn holds_packets(def: &TrackDefOwned) -> bool {
    let (ItemsOwned::ShrinkWrap(item) | ItemsOwned::WireWeaver { item: Some(item), .. }) = &def.items else {
        return false;
    };
    item.krate.crate_id.as_str() == PACKET_CRATE && item.path.as_str() == PACKET_PATH
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{Camera, store};
    use sw_capture::{EventsTrack, TrackHints};

    #[test]
    fn a_packet_is_defined_where_its_crate_says() {
        assert_eq!(eventfull_core::crate_version().crate_id, PACKET_CRATE);
    }

    #[test]
    fn a_packet_track_is_a_camera_and_a_track_of_its_keys_is_none() {
        let captures = store();
        let camera = Camera::of_frames(3).record(&captures, 1);
        assert!(is_camera(captures.store(), camera).expect("readable"));

        let mut capture = captures.begin(2).expect("a run");
        let shape = EventsTrack {
            label: "keys",
            dimensions: &[],
            item_crate: eventfull_core::crate_version(),
            item_path: eventfull_core::KEY_PATH,
            item_wire: eventfull_core::WIRE_WITHOUT_BLOBS,
            spans: false,
        };
        let (track, writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
        drop(writer);
        let keys = TrackRef { run: capture.id(), track };
        capture.close().expect("closed");
        assert!(!is_camera(captures.store(), keys).expect("readable"));
        assert!(may_be_camera(captures.store(), camera));
        assert!(!may_be_camera(captures.store(), keys));
    }

    #[test]
    fn a_run_that_is_not_there_is_no_camera() {
        let elsewhere = Camera::of_frames(3).record(&store(), 7);
        assert!(!may_be_camera(store().store(), elsewhere));
    }
}
