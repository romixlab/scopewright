//! A bus's frame track as the app makes it (CAN-2): the received frames of `ww_can_bus`, on a run that carries that
//! crate's API bundle, so a filter and the ID heat map read a frame's fields without the crate.

use crate::FRAME_PATH;
use sw_capture::{Captures, EventsTrack};
use ww_can_bus::{FULL_VERSION, SNAPSHOT_API_HASH, SNAPSHOT_BUNDLE, WIRE};

/// The label of a bus's frame track, the first segment of its key.
pub const FRAME_LABEL: &str = sw_can_items::CAN_LABEL;
/// The dimension that tells one bus's frame track from another's.
pub const BUS_DIMENSION: &str = sw_can_items::CAN_BUS_DIMENSION;

/// The shape of the frame track of the bus `dimensions` name: a span per frame, from its start of frame to its end on
/// the bus ([crate::wire]), its item an [ww_can_bus::RxFrameOwned] of the `ww_can_bus` version the app is built with.
pub fn frame_track<'a>(dimensions: &'a [(&'a str, &'a str)]) -> EventsTrack<'a> {
    EventsTrack {
        label: FRAME_LABEL,
        dimensions,
        item_crate: FULL_VERSION,
        item_path: FRAME_PATH,
        item_wire: WIRE,
        spans: true,
    }
}

/// `captures`, each run they begin carrying the API bundle of a [frame_track]'s frames.
pub fn carrying_frames(captures: Captures) -> Captures {
    captures.carrying(FULL_VERSION, &SNAPSHOT_API_HASH, SNAPSHOT_BUNDLE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::{Tick, TrackHints};
    use sw_session_clock::SessionClock;
    use ww_api::prelude::{MaxLen, U11};
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};

    #[test]
    fn a_frame_track_names_the_bundle_its_run_carries() {
        let captures = carrying_frames(Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory"));
        let mut capture = captures.begin(1).expect("a run");
        let (track, mut frames) = capture
            .add_events(&frame_track(&[(BUS_DIMENSION, "can0")]), TrackHints::default())
            .expect("the frame track");
        let run = capture.id();
        let id = CanId::Standard(U11::new(0x123).expect("11 bits"));
        let frame = FrameOwned {
            id,
            kind: FrameKind::Data,
            data: MaxLen::new(vec![1, 2]).expect("at most 64 bytes"),
        };
        let bytes = RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect("the frame encodes");
        frames.push(Tick(0), Tick(10), 0, &bytes).expect("the frame written");
        drop(frames);
        capture.close().expect("the run closed");
        let described = captures.store().described(run).expect("the run described");
        let def = described
            .tracks
            .values()
            .find(|def| sw_capture::eventfull_store::describe::track_def_id(def) == track);
        let Some(eventfull_core::ItemsOwned::ShrinkWrap(ty)) = def.map(|def| &def.items) else {
            panic!("the frame track's items are typed: {def:?}");
        };
        assert_eq!(ty.bundle, SNAPSHOT_API_HASH, "the track names ww_can_bus's bundle");
        assert_eq!(ty.krate.crate_id, "ww_can_bus");
        let carried = described.bundles.get(ty.bundle.as_slice()).expect("the run carries the bundle");
        assert_eq!(&**carried, SNAPSHOT_BUNDLE);
    }
}
