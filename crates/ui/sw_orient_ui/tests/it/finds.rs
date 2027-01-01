//! "Find from the data" and the three motions (TL-386): the answers are shown, and only a pick of the person changes the track.

use crate::bench::{Window, is_at, put_playhead, recorded, sensed, window};
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Orientations as _, Session as _, TrackOrientationInfoOwned};
use sw_api_types::TrackRef;
use sw_orient_ui::OrientationWidget;
use sw_panel_testkit::{Bench, shows, texts, until};
use wire_weaver::CallContext;

const FIND: &str = "Find from the data\u{2026}";

/// Frames until a widget scrolled to is drawn in its new place.
const SCROLL_STEPS: usize = 8;

/// What the track says now.
fn said(bench: &Bench, track: TrackRef) -> TrackOrientationInfoOwned {
    let served = bench.commands.clone().served();
    block_on(served.session().orientations().get(&CallContext::local(), track.track)).expect("the track is there")
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.step();
}

#[test]
fn the_answers_are_shown_with_their_errors_and_only_a_pick_keeps_one() {
    let (bench, imu) = sensed();
    let mut h = window(&bench, OrientationWidget::on(imu));
    assert!(shows(&h, "No model is shown"), "{:?}", texts(&h));
    click(&mut h, FIND);
    until(&mut h, "the answers", |h| shows(h, "The first fits what was measured"));
    assert!(shows(&h, "\u{b0} off"), "each has its error: {:?}", texts(&h));
    assert!(shows(&h, "that fit worse"), "the rest is under a fold: {:?}", texts(&h));
    assert!(!said(&bench, imu).is_kept, "nothing is kept by itself");

    click(&mut h, "wxyz, body to world, Z up");
    until(&mut h, "the pick", |_| said(&bench, imu).is_kept);
    assert!(said(&bench, imu).words.as_str().starts_with("wxyz, body to world, Z up"));
}

#[test]
fn a_sensor_without_an_accelerometer_says_that_it_cannot_decide() {
    let (bench, imu) = recorded();
    let mut h = window(&bench, OrientationWidget::on(imu));
    click(&mut h, FIND);
    until(&mut h, "the verdict", |h| shows(h, "Cannot decide. No accelerometer"));
}

#[test]
fn a_motion_takes_the_time_shown_and_a_sensor_never_tilted_says_no_mounting() {
    let (bench, imu) = recorded();
    let mut h = window(&bench, OrientationWidget::on(imu));
    click(&mut h, FIND);
    for (at, motion) in [(1_500, "Held level"), (2_000, "Tilted forward"), (2_500, "Turned left")] {
        put_playhead(&bench, at);
        // the hint above the buttons names the playhead too: only the model says which time is shown
        until(&mut h, "the time of the motion", |h| is_at(h.state().view.turned(), at));
        // the motions stand below the answers, in a part that scrolls
        h.get_by_label(motion).scroll_to_me();
        h.run_steps(SCROLL_STEPS);
        click(&mut h, motion);
    }
    until(&mut h, "why not", |h| shows(h, "The motions say no mounting"));
    assert_eq!(said(&bench, imu).orientation.and_then(|orientation| orientation.mounting), None, "nothing is kept");
}
