//! Lanes dragged by their heads stay in their new order in the project (eventfull TL-18).

use crate::session::TestSession;
use crate::sound::{opened_channels, opened_in, person_at_held};
use crate::{State, harness_of, settle};
use egui::{Event, Modifiers, PointerButton, vec2};
use egui_kittest::Harness;
use sw_timeline_ui::TimelinePanel;
use ww_si::Nanos;

/// Samples a second of the clips.
const RATE: u32 = 8_000;

fn button(h: &mut Harness<'static, State>, pos: egui::Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

#[test]
fn a_dragged_lane_opens_again_where_it_was_dropped() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let saw: Vec<i64> = sw_sound_testkit::saw(16).take(8_000).collect();
    // two clips at one time are two lanes; the helper tells the first one's track
    let track = opened_in(&commands, dir.path(), RATE, &saw);
    opened_channels(&commands, dir.path(), (RATE, 1), &saw, Nanos::new(0));
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    assert_eq!(commands.view_layout(), None, "a layout nobody touched is not kept");

    let head = |h: &Harness<'static, State>| h.state().panel.head_rect(track).expect("on screen");
    let before = head(&h);
    let from = before.center();
    let to = from + vec2(0.0, before.height() * 0.9);
    h.event(Event::PointerMoved(from));
    button(&mut h, from, true);
    for i in 1..=10_u8 {
        h.event(Event::PointerMoved(from + (to - from) * (f32::from(i) / 10.0)));
        h.step();
    }
    button(&mut h, to, false);
    settle(&mut h);
    let after = head(&h);
    assert!(after.top() >= before.bottom(), "{before:?} went under the other: {after:?}");
    assert!(commands.view_layout().is_some(), "the project keeps the order");

    let mut again = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut again);
    assert_eq!(head(&again), after, "a new panel shows it there");
}
