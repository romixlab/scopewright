//! An idle session holds the view still: the session's clock goes on, but nothing records, so the window, the ruler
//! and the lines under the pointer stay where they are. A recording takes the view along (TL-231).

use crate::not_recording::stop_at;
use crate::record::Bench;
use crate::session::TestSession;
use crate::{PERSON, SteppingClock, harness, settle};
use egui::pos2;
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_actors::{Actors, Settings};
use sw_session_host::Clock as _;

/// How far the session's clock moves between two looks at the panel: past the fresh window's 10 s in a few looks.
const LOOK_NS: i64 = 4_000_000_000;
/// How many looks the test takes.
const LOOKS: i64 = 5;

/// A fresh session: nothing mounted, nothing recorded, on a clock the test moves.
pub(crate) fn fresh() -> (Arc<SteppingClock>, TestSession) {
    let clock = Arc::new(SteppingClock::new(0));
    let actors = Actors::new(PERSON, Settings::default(), clock.now()).expect("the person joins");
    let commands = TestSession::new(Arc::new(actors), clock.clone());
    (clock, commands)
}

/// TL-231: a fresh untitled session opened in Follow, so the ruler scrolled with the session's clock, its labels
/// shifting every frame, and the line under the pointer drifted away from it.
#[test]
fn a_fresh_session_holds_the_view_while_its_clock_goes_on() {
    let (clock, commands) = fresh();
    let mut h = harness(commands);
    settle(&mut h);
    assert!(h.state().panel.is_empty(), "nothing records");
    assert!(!h.state().panel.follows(), "an idle session does not follow its clock");
    let lanes = h.state().panel.lanes_rect().expect("the lane area is drawn");
    h.hover_at(pos2(lanes.left() + lanes.width() * 0.3, lanes.center().y));
    h.step();
    let window = h.state().panel.window().expect("the view is drawn");
    let first = h.render().expect("a render");
    for look in 1..=LOOKS {
        clock.now_ns.store(look * LOOK_NS, Ordering::SeqCst);
        for _ in 0..4 {
            h.step();
        }
        assert_eq!(h.state().panel.window(), Some(window), "the window stays at {} s of session time", look * 4);
        assert!(h.render().expect("a render") == first, "the ruler and the lines stay put at {} s", look * 4);
    }
}

/// A recording that starts takes the view along: the window follows the session's time while it runs.
#[test]
fn a_recording_turns_follow_on_and_the_window_moves_with_it() {
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    assert!(!h.state().panel.follows(), "nothing records yet");
    let before = h.state().panel.window().expect("the view is drawn");
    bench.record(&["plug.current"]);
    settle(&mut h);
    assert!(h.state().panel.follows(), "the recording turns follow on");
    bench.clock.now_ns.store(LOOKS * LOOK_NS, Ordering::SeqCst);
    h.step();
    let after = h.state().panel.window().expect("the view is drawn");
    assert!(
        after.start().get() > before.start().get(),
        "the window moved with the recording: {before:?} to {after:?}"
    );
}

/// The follow button at rest went after the session's clock: the window jumped past the last run and slid on (TL-231).
#[test]
fn follow_after_the_recording_ended_stays_with_the_data() {
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    bench.record(&["plug.current"]);
    settle(&mut h);
    stop_at(&bench, LOOK_NS);
    h.run_steps(120);
    assert!(!h.state().panel.follows(), "the recording ended, and follow with it");
    let window = h.state().panel.window().expect("the view is drawn");

    h.get_by_label(eventfull_timeline::ruler::FOLLOW_LABEL).click();
    h.run_steps(120);
    assert!(h.state().panel.follows(), "the click turned follow on");
    for look in 2..=LOOKS {
        bench.clock.now_ns.store(look * LOOK_NS, Ordering::SeqCst);
        h.run_steps(4);
        assert_eq!(h.state().panel.window(), Some(window), "the window stays at {} s of session time", look * 4);
    }
}

/// The window's head names the session: an untitled one is `untitled`, never a fixed "Session".
#[test]
fn the_windows_head_names_the_session() {
    let (_clock, commands) = fresh();
    let mut h = harness(commands);
    settle(&mut h);
    let head = h.get_by_label(sw_commands::UNTITLED).rect();
    let lanes = h.state().panel.lanes_rect().expect("the lane area is drawn");
    assert!(head.max.y <= lanes.top(), "the name stands in the head, over the lanes: {head:?}, {lanes:?}");
    assert!(h.query_by_label("eventfull").is_none(), "no fixed word in the name's place");
}
