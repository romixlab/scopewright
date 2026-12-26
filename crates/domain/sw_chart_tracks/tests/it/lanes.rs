//! Which recording of a lane a chart reads.

use crate::Made;
use sw_api_types::TrackId;
use sw_chart_tracks::{holds_items, lane_of, lanes_of};

#[test]
fn a_lane_is_read_from_the_recording_that_is_written() {
    let made = Made::new(&sw_can::frame_track(&[]));
    let store = made.captures.store();
    assert_eq!(lane_of(store, made.track), Some(made.track()));
    assert_eq!(lanes_of(store), [made.track()]);
    assert_eq!(lane_of(store, TrackId(1)), None, "no such lane");
    assert_eq!(holds_items(store, made.track), Some(true));
    assert_eq!(holds_items(store, TrackId(1)), None);
}
