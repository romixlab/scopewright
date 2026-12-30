//! Which dongles are followed closely, and what twenty of them cost.

use super::rack::{Rack, View, WINDOW};
use egui::vec2;
use portwright_api::Ampere;
use sw_panel_testkit::{shows, until};
use ve_widget::Widget as _;

/// How many dongles are followed closely, as the tile's status says it.
fn near(h: &View<'_>) -> usize {
    let stats = h.state().widget.frame_spec().stats;
    let near = stats.iter().find(|(name, _)| name == "followed closely");
    near.and_then(|(_, count)| count.parse().ok()).expect("the status says it")
}

#[test]
fn only_the_tiles_in_view_are_followed_closely() {
    let rack = Rack::of(20);
    // the first two rows of six
    let mut h = rack.open(vec2(WINDOW.x, 330.0));
    rack.until(&mut h, "every dongle", |h| shows(h, "20 live"));
    rack.until(&mut h, "the tiles in view", |h| near(h) == 12);
    h.hover_at(egui::pos2(600.0, 250.0));
    h.step();
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -2_000.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    // two rows of six, one of them cut by the edge, and the last one of two
    rack.until(&mut h, "the last rows", |h| near(h) == 14);
}

#[test]
fn one_out_of_view_still_tells_its_state() {
    let rack = Rack::of(8);
    let mut h = rack.open(vec2(WINDOW.x, 200.0));
    rack.until(&mut h, "every dongle", |h| shows(h, "8 live"));
    rack.until(&mut h, "the tiles in view", |h| near(h) == 6);
    rack.mocks[7].with(|state| {
        state.plug_vbus = portwright_api::VbusState::Tripped(portwright_api::GuardTrip::OverCurrent);
        state.reading.current = Ampere::milli(0);
    });
    // a second of the device's clock is the longest a far one takes to tell it
    rack.mocks[7].advance(ww_si::Millis::new(1_000));
    until(&mut h, "its trip", |h| shows(h, "1 tripped"));
}
