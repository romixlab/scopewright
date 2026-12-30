//! The transport of the app's bottom bar (TL-286): playback is the timeline's alone, so it runs, pauses, stops and
//! jumps while the session records, and goes on while another page shows. The playhead moves by a clock the test
//! holds.

use crate::record::Bench;
use crate::runs::{FIRST_NS, panel_on};
use crate::session::TestSession;
use crate::{State, harness_of, settle};
use egui::accesskit::Role;
use egui::pos2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_time::FloatSecs;
use eventfull_view::{ManualPlayClock, Window};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_timeline_ui::{BACK, NEXT, STOP, THROUGH, TimelinePanel};
use ww_si::Fixed;

pub(crate) const PLAY: &str = "Play";
pub(crate) const PAUSE: &str = "Pause";
/// Nanoseconds in a second.
const SEC_NS: i64 = 1_000_000_000;
/// Where the recording stands before play.
const RECORDED_NS: i64 = 8 * SEC_NS;
/// How far one [play_on] takes the playhead.
const PLAYED_NS: i64 = SEC_NS;
/// How far a playhead may lie off a whole second: a step of the clock in f64 seconds, rounded to a tick.
const ROUND_NS: i64 = 1_000;

/// Frames that hold a glide of the window.
const GLIDE_FRAMES: usize = 30;

/// The timeline with the app's bar over the session `commands`, its playhead on `clock`.
pub(crate) fn window(commands: TestSession, clock: &ManualPlayClock) -> Harness<'static, State> {
    let mut panel = TimelinePanel::default();
    panel.set_play_clock(Arc::new(clock.clone()));
    let mut h = harness_of(commands, panel);
    h.state_mut().bar = true;
    settle(&mut h);
    h
}

/// A recording of a device's current that runs, up to [RECORDED_NS], in a window with the bar.
fn recording(clock: &ManualPlayClock) -> (Bench, Harness<'static, State>) {
    let bench = Bench::new();
    let tape = bench.record(&["plug.current"]);
    for (nth, at) in (SEC_NS..=RECORDED_NS).step_by(1_000_000_000).enumerate() {
        let current = i32::try_from(nth).expect("few samples");
        bench.send(tape, at, |pw0| pw0.plug().measure(Fixed::new(100 * current)));
    }
    let h = window(bench.commands.clone(), clock);
    (bench, h)
}

/// Presses the bar's button `name`, and gives the timeline the frames to follow.
pub(crate) fn press(h: &mut Harness<'static, State>, name: &str) {
    button(h, name).click();
    h.run_steps(3);
}

/// The bar's button `name`.
fn button<'h>(h: &'h Harness<'static, State>, name: &'h str) -> egui_kittest::Node<'h> {
    h.get_by_role_and_label(Role::Button, name)
}

/// Clicks the lanes a third of the way across: where that puts the playhead.
pub(crate) fn put_playhead(h: &mut Harness<'static, State>) -> i64 {
    let lanes = h.state().panel.lanes_rect().expect("the lanes are drawn");
    let at = pos2(lanes.left() + lanes.width() * 0.33, lanes.center().y);
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
        h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers });
        h.step();
    }
    h.step();
    playhead(h)
}

/// Where the playhead stands, nanoseconds of session time.
pub(crate) fn playhead(h: &Harness<'static, State>) -> i64 {
    h.state().panel.cursor().expect("a playhead").0
}

/// What the view shows.
fn view(h: &Harness<'static, State>) -> Window {
    h.state().panel.window().expect("the view is drawn")
}

/// The playhead's clock goes on by [PLAYED_NS].
pub(crate) fn play_on(h: &mut Harness<'static, State>, clock: &ManualPlayClock) {
    clock.step(FloatSecs::of(1.0));
    h.run_steps(2);
}

/// Whether the playhead stands [PLAYED_NS] past `from`.
fn went_on(h: &Harness<'static, State>, from: i64) -> bool {
    (playhead(h) - from - PLAYED_NS).abs() <= ROUND_NS
}

/// The recording goes on by a second; whether the view went with it.
fn recording_moves_the_view(h: &mut Harness<'static, State>, bench: &Bench) -> bool {
    let before = view(h);
    bench.clock.now_ns.fetch_add(SEC_NS, Ordering::SeqCst);
    h.run_steps(2);
    view(h) != before
}

/// Play holds the view at the playhead, pause leaves it there and stop gives it back to the recording, which none of
/// them ends.
#[test]
fn playback_runs_and_ends_while_the_session_records() {
    let clock = ManualPlayClock::new();
    let (bench, mut h) = recording(&clock);
    assert!(h.state().panel.follows(), "the view follows the recording");
    let from = put_playhead(&mut h);
    assert!(from < RECORDED_NS, "the playhead stands in what is recorded: {from}");

    press(&mut h, PLAY);
    play_on(&mut h, &clock);
    assert!(went_on(&h, from), "play moves the playhead from {from}: {}", playhead(&h));
    h.run_steps(GLIDE_FRAMES);
    assert!(!recording_moves_the_view(&mut h, &bench), "the view stays with the playhead");

    press(&mut h, PAUSE);
    let paused = playhead(&h);
    play_on(&mut h, &clock);
    assert_eq!(playhead(&h), paused, "pause holds the playhead");
    assert!(!recording_moves_the_view(&mut h, &bench), "paused, the view stays at the playhead");

    press(&mut h, STOP);
    assert_eq!(playhead(&h), from, "stop puts the playhead back where play began");
    assert!(recording_moves_the_view(&mut h, &bench), "stopped, the view follows the recording again");
    assert!(bench.commands.records(), "the recording runs through it all");
    assert_eq!(h.state().panel.error(), None);
}

/// The bar's first play stops at the recording's end, the second clicked meanwhile plays on past it, and each button
/// pauses what the second plays (TL-356).
#[test]
fn the_second_play_goes_on_from_the_first_and_both_pause_it() {
    let clock = ManualPlayClock::new();
    let (_bench, mut h) = recording(&clock);
    h.ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
    let tip = |h: &mut Harness<'static, State>, name: &str, says: &str| {
        let at = button(h, name).rect().center();
        h.hover_at(pos2(1.0, 1.0));
        h.step();
        h.hover_at(at);
        h.run_steps(40);
        h.query_by_label_contains(says).is_some()
    };
    let through = "Plays on through the gaps to the end of the project (Shift+Space";
    assert!(tip(&mut h, PLAY, "pauses at the end of the recording"), "the first says where it stops");
    assert!(tip(&mut h, THROUGH, through), "the second says that it does not");
    for pauses in [THROUGH, PAUSE] {
        put_playhead(&mut h);
        press(&mut h, PLAY);
        assert!(tip(&mut h, THROUGH, through), "the first kind plays: the second offers to go on");
        press(&mut h, THROUGH);
        let from = playhead(&h);
        play_on(&mut h, &clock);
        assert!(went_on(&h, from), "it plays on from {from}: {}", playhead(&h));
        assert!(!tip(&mut h, THROUGH, through), "lit, the second pauses");
        press(&mut h, pauses);
        let paused = playhead(&h);
        play_on(&mut h, &clock);
        assert_eq!(playhead(&h), paused, "{pauses} pauses it");
    }
}

/// The jump back puts the playhead at the recording's start: play goes on from there, and while nothing plays the view
/// goes with it. The jump forward puts it at the end.
#[test]
fn the_jumps_go_to_the_recordings_ends() {
    let clock = ManualPlayClock::new();
    let (bench, mut h) = recording(&clock);
    put_playhead(&mut h);
    press(&mut h, PLAY);
    play_on(&mut h, &clock);
    press(&mut h, BACK);
    let start = playhead(&h);
    assert!((0..=SEC_NS).contains(&start), "the playhead is at the start: {start}");
    play_on(&mut h, &clock);
    assert!(went_on(&h, start), "play goes on from the start: {}", playhead(&h));

    press(&mut h, PAUSE);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::OpenBracket);
    h.run_steps(3);
    assert_eq!(playhead(&h), start, "the key does as the button");
    assert!(button(&h, BACK).accesskit_node().is_disabled(), "at the start there is nothing before");
    h.run_steps(GLIDE_FRAMES);
    assert!(!recording_moves_the_view(&mut h, &bench), "the view stays at the start");

    press(&mut h, NEXT);
    assert!(playhead(&h) >= RECORDED_NS, "the jump forward ends at the end: {}", playhead(&h));
    button(&h, BACK).click_modifiers(egui::Modifiers::COMMAND);
    h.run_steps(3);
    assert_eq!(playhead(&h), start, "Ctrl+click goes to the session's start");
}

/// On a page not shown the timeline plays on, and the bar's buttons reach it.
#[test]
fn playback_goes_on_while_another_page_shows() {
    let clock = ManualPlayClock::new();
    let (_bench, mut h) = recording(&clock);
    let from = put_playhead(&mut h);
    press(&mut h, PLAY);
    h.state_mut().page = crate::Page::Away;
    h.run_steps(3);
    let left = playhead(&h);
    play_on(&mut h, &clock);
    assert!(went_on(&h, left), "the playhead moves unseen: {left} to {}", playhead(&h));
    press(&mut h, PAUSE);
    let paused = playhead(&h);
    play_on(&mut h, &clock);
    assert_eq!(playhead(&h), paused, "the bar pauses the timeline unseen");
    press(&mut h, STOP);
    assert_eq!(playhead(&h), from);
}

/// egui may draw a frame in two passes, and both see its click: the timeline does what it asked once.
#[test]
fn a_click_in_a_frame_drawn_twice_acts_once() {
    let clock = ManualPlayClock::new();
    let (_bench, mut h) = recording(&clock);
    put_playhead(&mut h);
    h.state_mut().twice = true;
    h.run_steps(2);
    press(&mut h, PLAY);
    assert!(h.query_by_role_and_label(Role::Button, PAUSE).is_some(), "it plays, not paused by the second pass");
    press(&mut h, PAUSE);
    assert!(h.query_by_role_and_label(Role::Button, PLAY).is_some(), "it rests, not played by the second pass");
}

/// The bar's controls say why they cannot act: all of them while the session holds nothing.
#[test]
fn an_empty_session_leaves_the_controls_shown_and_off() {
    let (_clock, commands) = crate::idle::fresh();
    let h = window(commands, &ManualPlayClock::new());
    for name in [PLAY, THROUGH, STOP, BACK, NEXT] {
        assert!(button(&h, name).accesskit_node().is_disabled(), "{name} is off");
    }
    let looping = h.get_by_role_and_label(Role::CheckBox, "Loop the selection");
    assert!(looping.accesskit_node().is_disabled(), "the loop is off");
}

/// Play from a time before a file's lane moves on in silence, and the lane's player takes over once the playhead
/// plays into it.
#[test]
fn play_from_before_a_lane_plays_into_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let clock = ManualPlayClock::new();
    let (mut h, _device, _track) = panel_on(dir.path(), &clock);
    h.state_mut().bar = true;
    h.run_steps(2);
    press(&mut h, THROUGH);
    assert!(!h.state().panel.plays(), "no lane where play began");
    let from = playhead(&h);
    assert!(from < FIRST_NS, "play began before the first file: {from}");
    #[expect(clippy::cast_precision_loss, reason = "a few seconds")]
    let ahead = (FIRST_NS - from) as f64 / 1e9;
    clock.step(FloatSecs::of(ahead - 0.1));
    h.run_steps(2);
    assert!(!h.state().panel.plays(), "still before the file");
    clock.step(FloatSecs::of(0.2));
    h.run_steps(4);
    assert!(h.state().panel.plays(), "the file's lane plays: {}", playhead(&h));
}

/// The jumps say what a click, one with Shift and one with Ctrl do, and with which keys (TL-356).
#[test]
fn the_jumps_say_what_each_click_does() {
    let (_bench, mut h) = recording(&ManualPlayClock::new());
    h.ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
    put_playhead(&mut h);
    for (name, coarse, fine, rewinds) in [
        (BACK, "Click: back to", "Ctrl+Shift+[", 1),
        (NEXT, "Click: on to", "Ctrl+Shift+]", 0),
    ] {
        let at = button(&h, name).rect().center();
        // egui shows no tooltip within 0.1 s of a click: past it, not on its edge
        h.run_steps(10);
        h.hover_at(at);
        h.run_steps(40);
        assert!(h.query_by_label_contains(coarse).is_some(), "{name}: a click");
        let on_lane = h.query_by_label_contains("Shift+Click: to the nearest start or end on any one lane");
        assert!(on_lane.is_some(), "{name}: one with Shift");
        assert!(h.query_by_label_contains(fine).is_some(), "{name}: its key");
        let rewind = h.query_all_by_label_contains("Ctrl+Click: to the session's start");
        assert_eq!(rewind.count(), rewinds, "{name}: one with Ctrl");
    }
}
