//! What the view says and draws at a playhead.

use crate::arm::Viewed;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_panel_testkit::{shows, texts};

#[test]
fn the_robot_stands_as_its_tracks_say_at_several_playheads() {
    let mut view = Viewed::bound();
    // the shoulder, the lift, the elbow, the grip that follows it, and the oldest value
    for (at, wanted) in [
        (11_500, ["10.0°", "0.0 mm", "5.0°", "-5.0°", "shoulder 500 ms old"]),
        (12_750, ["20.0°", "200.0 mm", "-67.0°", "67.0°", "shoulder 750 ms old"]),
        (13_000, ["30.0°", "300.0 mm", "-103.0°", "103.0°", "shoulder 0 ns old"]),
        (13_499, ["30.0°", "300.0 mm", "-103.0°", "103.0°", "shoulder 499 ms old"]),
    ] {
        view.put(at);
        view.says(&wanted);
        view.says(&["clocks within 250 µs"]);
        assert!(!shows(&view.h, "Beyond limits") && !shows(&view.h, "drawn grey"), "at {at}: {:?}", texts(&view.h));
    }
}

#[test]
fn a_joint_without_a_value_is_named_and_the_others_keep_theirs() {
    let mut view = Viewed::bound();
    view.put(11_000);
    view.says(&["No value, drawn grey: lift, elbow, grip", "10.0°", "the first sample comes later"]);
    view.put(18_000);
    view.says(&["No value, drawn grey: lift, elbow, grip", "80.0°", "the recording ended before"]);
    view.put(13_000);
    view.says(&["300.0 mm"]);
    assert!(!shows(&view.h, "drawn grey"), "they have values again");
}

#[test]
fn a_joint_beyond_its_limits_is_marked_and_not_held_back() {
    let mut view = Viewed::bound();
    view.put(14_250);
    view.says(&[
        "500.0 mm",
        "100.0 mm above its limits",
        "Beyond limits: lift 100.0 mm above its limits",
    ]);
}

#[test]
fn without_a_playhead_the_view_says_how_to_get_one() {
    let view = Viewed::bound();
    assert!(shows(&view.h, "The playhead is nowhere"), "{:?}", texts(&view.h));
}

#[test]
fn a_window_that_goes_waits_for_what_it_gave_the_gpu() {
    let view = Viewed::bound();
    let is_drawn = Arc::new(AtomicBool::new(false));
    // held on purpose, as the context of a window holds it
    let gpu = view.h.state().gpu().clone();
    let drawn = Arc::clone(&is_drawn);
    gpu.queue.on_submitted_work_done(move || drawn.store(true, Ordering::Release));
    drop(view);
    assert!(is_drawn.load(Ordering::Acquire), "a test may end here, and its process with it");
}

#[test]
fn nothing_is_drawn_anew_while_nothing_changes() {
    let mut view = Viewed::bound();
    view.put(13_000);
    view.says(&["300.0 mm"]);
    view.h.run_steps(20);
    let delay = view.h.output().viewport_output.values().map(|view| view.repaint_delay).min();
    assert!(delay.is_none_or(|delay| delay.as_millis() > 100), "it asks for a frame in {delay:?}");
}

#[test]
fn the_view_looks_as_it_did() {
    let mut view = Viewed::bound();
    view.put(14_250);
    view.says(&["500.0 mm"]);
    view.h.run_steps(8);
    view.h.snapshot_options("robot_view", &sw_panel_testkit::snapshot_options());
}
