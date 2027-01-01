//! Packets that came late to their capture, and where they stand.

use crate::{DATAGRAM, frame};
use sw_api_types::{ItemRef, TrackRef};
use sw_capture::EventsTrack;
use sw_late_testkit::LateTrack;
use sw_net::{item_of, place_of, same_packet};
use sw_net_items::{FRAME_PATH, FRAMES_LABEL, ITEMS_VERSION, WIRE};
use ww_api::prelude::SerializeShrinkWrap as _;

#[test]
fn a_packet_that_came_late_has_a_place_and_is_found_there_by_its_own_run() {
    let shape = EventsTrack {
        label: FRAMES_LABEL,
        dimensions: &[],
        item_crate: ITEMS_VERSION,
        item_path: FRAME_PATH,
        item_wire: WIRE,
        spans: false,
    };
    let mut room = [0; 512];
    let packet = frame(&DATAGRAM).to_ww_bytes(&mut room).expect("a frame encodes").to_vec();
    let mut made = LateTrack::new(&shape);
    for at in [10, 20, 30] {
        made.push(at, &packet);
    }
    made.push_late(20, &packet);
    let made = made.close();
    let [(holder, ordinal)] = made.late()[..] else {
        panic!("one packet came late")
    };
    let track = TrackRef { run: made.run, track: made.track };
    let late = ItemRef { run: holder, track: made.track, ordinal };
    let own = ItemRef { run: made.run, track: made.track, ordinal: 2 };

    let place = place_of(&made.captures, late).expect("it reads").expect("it is there");
    assert_eq!(
        (place.track, place.at.raw(), place.nth.get()),
        (track, 20, 1),
        "after the one of the run at that time"
    );
    assert_eq!(item_of(&made.captures, place).expect("it reads"), Some(late));
    assert_eq!(same_packet(&made.captures, late, track).expect("it reads"), Some(place));
    let after = place_of(&made.captures, own).expect("it reads").expect("it is there");
    assert_eq!((after.at.raw(), after.nth.get()), (30, 0));
    assert_eq!(item_of(&made.captures, after).expect("it reads"), Some(own), "no late one counts into its number");
}
