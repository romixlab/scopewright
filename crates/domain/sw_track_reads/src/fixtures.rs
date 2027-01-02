//! Tracks in memory for the tests of what reads them.

use super::{Placed, name};
use sw_api_types::{RunId, TrackRef};
use sw_capture::{Captures, ClockPlace, EventsTrack, Tick, Ticks, TrackHints};
use sw_capture_api::{TrackInfoOwned, TrackKind};
use ww_api::prelude::MaxLen;

/// A track of its own run, holding `items` items, from tick 0 on, one apart.
///
/// # Panics
///
/// When the store in memory does not take them.
pub fn placed(items: usize) -> Placed {
    placed_apart(items, Ticks(1))
}

/// As [placed], `step` apart.
///
/// # Panics
///
/// When the store in memory does not take them.
pub fn placed_apart(items: usize, step: Ticks) -> Placed {
    let captures = Captures::in_memory(sw_session_clock::SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let shape = EventsTrack {
        label: "text",
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "Text",
        item_wire: sw_items::WIRE,
        spans: false,
    };
    let (id, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    for at in 0..items {
        let at = Tick(at as i64 * step.0);
        writer.push(at, at, 0, b"x").expect("the item is written");
    }
    writer.seal().expect("what was written is final");
    let info = TrackInfoOwned {
        track: TrackRef { run: RunId { record: [0; 16], nonce: 0 }, track: id },
        source: None,
        name: name("text"),
        file: None,
        computed_from: MaxLen::default(),
        kind: TrackKind::Points,
        tape: None,
        open: true,
        on_timeline: false,
    };
    let source = sw_reader::TrackSource::Written { run: capture.snapshot(), cache: captures.store().cache().clone() };
    Placed::of_test(info, source, ClockPlace::SESSION)
}
