//! A signal of a VCD file that an earlier version stored as items, a span for each value (FILE-38), is drawn with its values.

use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::{harness, settle};
use egui_kittest::kittest::Queryable as _;
use sw_capture::{EventsTrack, Tick, TickSpan, TrackHints};
use sw_items::tape::FILE_DIMENSION;
use sw_items::wave::{WAVE_LEVELS_PATH, WaveLevelsOwned, WaveTime, WaveWidth};
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};

/// How long the value lasts.
const SECOND_NS: i64 = 1_000_000_000;

#[test]
fn a_signal_stored_as_items_is_drawn_and_tells_its_value() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let captures = commands.captures();
    let mut capture = captures.begin(1).expect("a run");
    let shape = EventsTrack {
        label: "top.bus",
        dimensions: &[(FILE_DIMENSION, "adder.vcd")],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: WAVE_LEVELS_PATH,
        item_wire: sw_items::WIRE,
        spans: true,
    };
    let (lane, mut items) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    let item = WaveLevelsOwned {
        width: WaveWidth::new(8),
        value: MaxLen::new(vec![0x2A]).expect("one byte"),
        other: MaxLen::default(),
        weak: MaxLen::default(),
        special: MaxLen::default(),
        time: WaveTime::Whole,
    };
    let payload = item.to_ww_bytes_owned().expect("it encodes");
    items.push(Tick(0), Tick(SECOND_NS), 0, &payload).expect("written");
    drop(items);
    let run = capture.id();
    capture.close().expect("closed");
    let span = TickSpan::new(Tick(0), Tick(SECOND_NS)).expect("in order");
    captures.show_over(run, &[lane], (captures.clock().key(), span)).expect("shown");

    let mut h = harness(commands);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    let rect = h.state().panel.lane_rect(lane).expect("the signal's lane is on screen");
    let window = h.state().panel.window().expect("the view is drawn");
    let along = (0.5 - window.start().get()) / window.span().get();
    h.hover_at(egui::pos2(rect.left() + rect.width() * along as f32, rect.center().y));
    // past egui's tooltip delay at 60 frames a second
    h.run_steps(60);
    assert!(h.query_by_label("0x2A").is_some(), "the tooltip of the span is titled with its value");
}
