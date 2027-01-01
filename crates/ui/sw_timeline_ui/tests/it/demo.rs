//! The start page's demo loop (PLAT-56): the bits scene draws the word on 8 bit lanes above the start card, the
//! transport holds it, it rests and starts again, a click or key pauses it, and Stop puts it back to its start. The PWM scene
//! (PLAT-59) draws the word in an XY tile beside its lanes. The CAN scene (PLAT-61) draws it across its filter lanes,
//! then in a heat map of frames per identifier.

use super::sound::press_with;
use super::xy::{phosphor_on, switched_on};
use super::{PERSON, Side, State, SteppingClock, harness_stepped};
use crate::session::TestSession;
use egui::{Event, Key, Modifiers, PointerButton, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_timeline::window::transport::THROUGH_LABEL;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{SESSION_NAME_MAX, Session as _};
use sw_api_types::ww_si::Micros;
use sw_demo::{Camera, Director};
use sw_session_host::Clock as _;
use sw_timeline_ui::{DEMO_TITLE, DemoXyWidget, ELSEWHERE, Start, THROUGH, TimelinePanel, demo_xy_scene, take_start};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_snapshots::Resolver;

/// A window tall enough for the scene's lane and the whole start card under it.
const SIZE: [f32; 2] = [900.0, 640.0];
/// egui's time a step moves on: the loop's longest step, so a scene takes few frames.
const STEP: f32 = 0.1;
/// Most steps a wait takes: two loops' worth.
const STEPS_MAX: usize = 1_200;

/// A window wide enough for the PWM scene's lanes, its XY tile and the whole start card.
const WIDE: [f32; 2] = [1_280.0, 640.0];

/// The API snapshots a build of this workspace sees, from its `Cargo.lock` only: the CAN scene reads its frames'
/// identifiers with them, as the app reads them with its own.
pub(crate) static SNAPSHOTS: LazyLock<Resolver> =
    LazyLock::new(|| Resolver::offline(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")));

/// The top filter lane's title: the lowest identifiers of the CAN scene's frames, its word's top row.
const TOP_FILTER: &str = "IDs 0x100-0x10F";

/// The bottom filter lane's title: the highest identifiers.
const BOTTOM_FILTER: &str = "IDs 0x170-0x17F";

/// A session with nothing in it, the timeline over it, the demo loop allowed and its first frame drawn.
fn demo() -> Harness<'static, State> {
    demo_over().0
}

/// [demo], and the commands of its session.
fn demo_over() -> (Harness<'static, State>, TestSession) {
    demo_sized(SIZE)
}

/// [demo_over] in a window of `size`.
fn demo_sized(size: [f32; 2]) -> (Harness<'static, State>, TestSession) {
    let (mut h, commands) = demo_unstarted(size, STEP);
    h.step();
    (h, commands)
}

/// [demo_sized] before its first frame, `step` seconds of egui's time between two frames.
fn demo_unstarted(size: [f32; 2], step: f32) -> (Harness<'static, State>, TestSession) {
    let clock = Arc::new(SteppingClock::new(0));
    let actors = Actors::new(PERSON, Settings::default(), clock.now()).expect("the person joins");
    let commands = TestSession::new(Arc::new(actors), clock);
    commands.set_snapshots(&SNAPSHOTS);
    let h = harness_stepped(commands.clone(), TimelinePanel::default(), (size, step));
    sw_timeline_ui::allow_demo(&h.ctx, true);
    (h, commands)
}

/// Steps until `done` holds of the harness.
fn until(h: &mut Harness<'_, State>, what: &str, done: impl Fn(&Harness<'_, State>) -> bool) {
    for _ in 0..STEPS_MAX {
        if done(h) {
            return;
        }
        h.step();
    }
    panic!("{what} did not come: the loop is at {:?}", h.state().panel.demo_at());
}

/// Steps until the loop is `at` or past it, before it starts again.
fn step_to(h: &mut Harness<'_, State>, at: Micros<u32>) {
    until(h, &format!("{at:?} into the loop"), |h| h.state().panel.demo_at().is_some_and(|now| now >= at));
}

/// Pauses the loop on the transport, then steps until the timeline drew what its store holds.
fn pause(h: &mut Harness<'_, State>) {
    h.get_by_label("Pause").click();
    h.step();
    until(h, "the paused scene settled", |h| h.state().panel.settled() && h.query_by_label("Play").is_some());
    h.step();
}

/// Whether the bits scene's lane shows.
fn lane_shows(h: &Harness<'_, State>) -> bool {
    h.query_by_label(sw_demo::GPIO_LABEL).is_some()
}

/// Whether the sound scene's sound lane shows.
fn sound_shows(h: &Harness<'_, State>) -> bool {
    h.query_by_label(sw_sound::LABEL).is_some()
}

#[test]
fn the_bits_scene_records_the_word_above_the_start_card_then_fits_it() {
    let mut h = demo();
    step_to(&mut h, Micros::new(3_000_000));
    pause(&mut h);
    let lane = h.get_by_label(sw_demo::GPIO_LABEL).rect();
    let title = h.get_by_label(DEMO_TITLE).rect();
    assert!(title.min.y > lane.max.y, "the start card under the lane: {title:?} under {lane:?}");
    h.snapshot_options("demo_recording", &sw_ui_testkit::snapshot_options());

    h.get_by_label(THROUGH_LABEL).click();
    step_to(&mut h, Micros::new(8_000_000));
    pause(&mut h);
    h.snapshot_options("demo_word", &sw_ui_testkit::snapshot_options());
}

#[test]
fn the_deep_zoom_shows_the_word_inside_a_column_then_single_samples() {
    let mut h = demo();
    step_to(&mut h, Micros::new(11_500_000));
    pause(&mut h);
    h.snapshot_options("demo_zoom_column", &sw_ui_testkit::snapshot_options());
    h.get_by_label(THROUGH_LABEL).click();
    step_to(&mut h, Micros::new(15_800_000));
    pause(&mut h);
    h.snapshot_options("demo_zoom_samples", &sw_ui_testkit::snapshot_options());
    h.get_by_label(THROUGH_LABEL).click();
    step_to(&mut h, Micros::new(16_900_000));
    assert!(lane_shows(&h), "the zoom comes back out before the rest");
}

/// Plays the loop from `from` to `to` and checks that in every frame the view shows the span a director beside it says:
/// all of it, with at most a tenth of its length more on each side. How many frames it checked.
fn keeps_to_the_camera(h: &mut Harness<'_, State>, (from, to): (Micros<u32>, Micros<u32>)) -> usize {
    let mut director = Director::new(None);
    let mut checked = 0;
    step_to(h, from);
    while let Some(at) = h.state().panel.demo_at().filter(|&at| at < to) {
        while director.at() < at {
            director.advance(Micros::new(at.get() - director.at().get())).expect("the scene records");
        }
        if let Camera::Show(said) = director.camera() {
            let shown = h.state().panel.demo_visible().expect("the scene shows");
            let margin = (said.end().0 - said.start().0) / 10 + 1;
            let (before, after) = (said.start().0 - shown.start().0, shown.end().0 - said.end().0);
            assert!(
                (0..=margin).contains(&before) && (0..=margin).contains(&after),
                "{at:?} into the loop the view shows {shown:?}, not {said:?}"
            );
            checked += 1;
        }
        h.step();
    }
    checked
}

/// The view stands on the camera's span in each frame of the zooms, not a glide behind it: paused, a glide would still
/// arrive, so the loop plays here.
#[test]
fn the_zooms_show_the_span_the_camera_says_in_every_frame() {
    let mut h = demo();
    let dive = keeps_to_the_camera(&mut h, (Micros::new(8_500_000), Micros::new(17_000_000)));
    assert!(dive >= 70, "8 s of the deep zoom in steps of 0.1 s: {dive}");
    let carrier = keeps_to_the_camera(&mut h, (Micros::new(35_000_000), Micros::new(42_000_000)));
    assert!(carrier >= 20, "the zoom into the PWM carrier: {carrier}");
}

#[test]
fn the_sound_scene_records_then_its_spectrogram_paints_the_word() {
    let mut h = demo();
    step_to(&mut h, Micros::new(20_000_000));
    pause(&mut h);
    assert!(sound_shows(&h) && !lane_shows(&h), "the sound records in a store of its own");
    let lane = h.get_by_label(sw_sound::LABEL).rect();
    assert!(h.get_by_label(DEMO_TITLE).rect().min.y > lane.max.y, "the start card under the sound");
    h.snapshot_options("demo_sound", &sw_ui_testkit::snapshot_options());
    h.get_by_label(THROUGH_LABEL).click();
    step_to(&mut h, Micros::new(26_000_000));
    pause(&mut h);
    h.snapshot_options("demo_spectrogram", &sw_ui_testkit::snapshot_options());
}

/// Plays the loop to `end` and checks that every lane of `kind` keeps one axis, at least from `lo` to `hi`, with no
/// mark where it widened.
fn keeps_one_axis(kind: sw_demo::LaneKind, end: Micros<u32>, (lo, hi): (f64, f64)) {
    let mut h = demo();
    let mut axes = Vec::new();
    for _ in 0..STEPS_MAX {
        let at = h.state().panel.demo_at();
        if at.is_some_and(|at| at >= end) {
            break;
        }
        for (axis, widened) in h.state().panel.demo_axes(kind) {
            assert_eq!(widened, 0, "no mark at {at:?}");
            if axes.last() != Some(&axis) {
                axes.push(axis);
            }
        }
        h.step();
    }
    let [axis] = axes.as_slice() else {
        panic!("one axis through the scene: {axes:?}")
    };
    let (low, high) = axis.fit_bounds();
    assert!(low <= lo && high >= hi, "{lo} to {hi} fits {low} to {high}");
}

/// The sound starts on the quiet floor and the word is far louder: the lane keeps one axis through the whole scene,
/// wide enough for the word, with no mark where it widened (PLAT-63).
#[test]
fn the_sound_lane_keeps_one_axis_from_the_floor_to_the_loudest_word() {
    keeps_one_axis(sw_demo::LaneKind::Sound, Micros::new(26_000_000), (-0.8, 0.8));
}

/// The filtered PWM outputs start at 0 and follow the word's outline: both lanes keep the axis of a whole duty
/// (PLAT-63).
#[test]
fn the_pwm_output_lanes_keep_the_axis_of_a_whole_duty() {
    keeps_one_axis(sw_demo::LaneKind::Filtered, Micros::new(36_000_000), (0.0, 1.0));
}

/// Whether the PWM scene's lanes show, all four.
fn pwm_shows(h: &Harness<'_, State>) -> bool {
    sw_demo::PWM_LABELS.iter().all(|label| h.query_by_label(label).is_some())
}

/// [demo_sized] at [WIDE] with the loop's XY view beside the timeline, as the app opens it, in every scene.
fn demo_with_xy() -> Harness<'static, State> {
    let (mut h, _) = demo_sized(WIDE);
    with_xy(&mut h);
    h
}

/// Opens the loop's XY view beside the timeline of `h`, which drew a frame.
fn with_xy(h: &mut Harness<'_, State>) {
    let mut side = Side::DemoXy(Box::default());
    side.widget().init(&h.state().cx);
    h.state_mut().side = Some(side);
}

/// The loop's XY view beside the timeline.
fn xy<'h>(h: &'h Harness<'_, State>) -> &'h DemoXyWidget {
    let Some(Side::DemoXy(xy)) = &h.state().side else {
        panic!("the loop's XY view is open");
    };
    xy
}

/// The points of the path the loop's XY view draws, while the scene has one.
fn xy_points(h: &Harness<'_, State>) -> Option<usize> {
    xy(h).points()
}

/// The scene of the loop with an XY pair, which the app opens the view for.
fn xy_scene(h: &Harness<'_, State>, commands: &TestSession) -> Option<u64> {
    demo_xy_scene(&h.ctx, commands.focused())
}

/// The app opens the XY view when a scene with a pair begins, and closes it with that scene.
#[test]
fn the_pwm_scene_alone_has_an_xy_pair_and_each_loop_s_is_another() {
    let (mut h, commands) = demo_over();
    assert_eq!(xy_scene(&h, &commands), None, "the bits have none");
    step_to(&mut h, Micros::new(30_000_000));
    let first = xy_scene(&h, &commands).expect("the PWM outputs");
    step_to(&mut h, Micros::new(41_000_000));
    assert_eq!(xy_scene(&h, &commands), Some(first), "the same scene to its end");
    step_to(&mut h, Micros::new(43_000_000));
    assert_eq!(xy_scene(&h, &commands), None, "the frames have none");
    until(&mut h, "the next loop", |h| h.state().panel.demo_at().is_some_and(|at| at < Micros::new(1_000_000)));
    step_to(&mut h, Micros::new(30_000_000));
    let second = xy_scene(&h, &commands).expect("the PWM outputs again");
    assert_ne!(second, first, "another scene, so its view opens again");
}

#[test]
fn the_pwm_scene_draws_the_word_in_its_xy_tile_then_zooms_into_the_carrier() {
    let mut h = demo_with_xy();
    step_to(&mut h, Micros::new(33_000_000));
    let before = xy_points(&h).expect("the XY tile beside the lanes");
    h.step();
    let grown = xy_points(&h).expect("the XY tile beside the lanes") - before;
    let cost = xy(&h).cost().expect("the tile drawn");
    assert!(phosphor_on(&h) && h.query_by_label("For ever").is_some(), "drawn as light that stays");
    assert!(!switched_on(&h, "Selection"), "without a selection's outline");
    assert!(grown > 0, "a frame reads the samples written since the last");
    assert!((1..=grown).contains(&cost.lit), "and lights only those: {} of {grown}", cost.lit);
    pause(&mut h);
    assert!(pwm_shows(&h) && !sound_shows(&h), "the PWM records in a store of its own");
    let drawn = xy_points(&h).expect("the XY tile beside the lanes");
    assert!((40_000..120_000).contains(&drawn), "half the word drawn by 4 s of 8: {drawn} points");
    let lane = h.get_by_label(sw_demo::PWM_LABELS[3]).rect();
    assert!(h.get_by_label(DEMO_TITLE).rect().min.y > lane.max.y, "the start card under the lanes");
    h.snapshot_options("demo_pwm", &sw_ui_testkit::snapshot_options());
    h.get_by_label(THROUGH_LABEL).click();
    step_to(&mut h, Micros::new(40_500_000));
    pause(&mut h);
    assert_eq!(xy_points(&h), Some(160_000), "the whole word: 8 s at 20 kHz");
    h.snapshot_options("demo_pwm_xy", &sw_ui_testkit::snapshot_options());
}

/// Whether the CAN scene's frames lane shows.
fn can_shows(h: &Harness<'_, State>) -> bool {
    h.query_all_by_label_contains(sw_demo::CAN_LABEL).next().is_some()
}

/// The words of every lane that says its result is stale.
fn stale_lanes(h: &Harness<'_, State>) -> Vec<String> {
    let text = |n: &egui_kittest::kittest::AccessKitNode<'_>| n.label().or_else(|| n.value()).unwrap_or_default();
    let says = |n: &egui_kittest::kittest::AccessKitNode<'_>| text(n).to_lowercase().contains("stale");
    h.query_all(egui_kittest::kittest::By::new().predicate(says))
        .map(|n| text(&n.accesskit_node()))
        .collect()
}

#[test]
fn the_can_scene_draws_the_word_across_its_filter_lanes_then_in_a_heat_map() {
    let mut h = demo();
    step_to(&mut h, Micros::new(45_000_000));
    pause(&mut h);
    assert!(can_shows(&h) && !pwm_shows(&h), "the frames record in a store of their own");
    let at = |title: &str| h.query_all_by_label_contains(title).next().expect("the filter lane").rect();
    let (top, bottom) = (at(TOP_FILTER), at(BOTTOM_FILTER));
    assert!(top.min.y < bottom.min.y, "the lowest identifiers on top, as the word's top row: {top:?} {bottom:?}");
    h.snapshot_options("demo_can", &sw_ui_testkit::snapshot_options());
    h.get_by_label(THROUGH_LABEL).click();
    step_to(&mut h, Micros::new(49_000_000));
    pause(&mut h);
    assert_eq!(stale_lanes(&h), Vec::<String>::new(), "every filter lane read all of the ended capture");
    h.snapshot_options("demo_can_filters", &sw_ui_testkit::snapshot_options());
    h.get_by_label(THROUGH_LABEL).click();
    step_to(&mut h, Micros::new(51_000_000));
    pause(&mut h);
    assert!(h.query_all_by_label_contains(TOP_FILTER).next().is_none(), "the filter lanes fold away");
    assert!(h.query_all_by_label_contains(sw_demo::HEAT_MAP_LABEL).next().is_some(), "into the heat map");
    assert_eq!(stale_lanes(&h), Vec::<String>::new(), "so did the heat map");
    h.snapshot_options("demo_can_heat_map", &sw_ui_testkit::snapshot_options());
}

#[test]
fn the_transport_holds_the_loop_and_plays_it_on() {
    let mut h = demo();
    step_to(&mut h, Micros::new(1_000_000));
    pause(&mut h);
    let held = h.state().panel.demo_at();
    for _ in 0..10 {
        h.step();
    }
    assert_eq!(h.state().panel.demo_at(), held, "paused, the loop holds");
    assert!(lane_shows(&h), "a pause is no stop: the scene stays");
    h.get_by_label(THROUGH_LABEL).click();
    h.step();
    h.step();
    assert!(h.state().panel.demo_at() > held, "played, it moves on");
}

#[test]
fn the_loop_rests_on_the_plain_start_page_then_starts_again() {
    let mut h = demo_with_xy();
    assert!(lane_shows(&h), "the scene shows from the first frame");
    step_to(&mut h, Micros::new(57_500_000));
    assert!(
        !lane_shows(&h) && !sound_shows(&h) && !pwm_shows(&h) && !can_shows(&h),
        "at rest the scene's lanes are gone"
    );
    assert_eq!(xy_points(&h), None, "and so is the XY path");
    h.get_by_label(DEMO_TITLE);
    until(&mut h, "the next loop", |h| h.state().panel.demo_at().is_some_and(|at| at < Micros::new(1_000_000)));
    h.step();
    assert!(lane_shows(&h), "the scene shows again");
}

/// Whether the loop holds still over `steps` frames, its scene shown and Play offered.
fn holds(h: &mut Harness<'_, State>, steps: usize) -> bool {
    let held = h.state().panel.demo_at();
    for _ in 0..steps {
        h.step();
    }
    held.is_some() && h.state().panel.demo_at() == held && h.query_by_label("Play").is_some()
}

/// Plays the loop on the transport: it moves on from `from` by about a frame, not from its start.
fn plays_on_from(h: &mut Harness<'_, State>, from: Micros<u32>) {
    h.get_by_label(THROUGH_LABEL).click();
    h.step();
    h.step();
    let at = h.state().panel.demo_at().expect("the loop goes on");
    assert!(at > from && at.get() < from.get() + 500_000, "played on from {from:?}: {at:?}");
}

#[test]
fn a_click_on_the_lanes_pauses_the_loop_and_play_goes_on() {
    let mut h = demo();
    step_to(&mut h, Micros::new(1_000_000));
    let at = pos2(SIZE[0] / 2.0, 200.0);
    press_with(&mut h, at, true, PointerButton::Primary);
    press_with(&mut h, at, false, PointerButton::Primary);
    h.step();
    let paused = h.state().panel.demo_at().expect("paused, not ended");
    assert!(holds(&mut h, 20), "it holds where it was");
    assert!(lane_shows(&h), "the scene stays");
    plays_on_from(&mut h, paused);
}

#[test]
fn a_key_pauses_the_loop_and_space_plays_it_on() {
    let mut h = demo();
    step_to(&mut h, Micros::new(1_000_000));
    let key = |h: &mut Harness<'_, State>, key| {
        for pressed in [true, false] {
            h.event(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
        h.step();
        h.step();
    };
    key(&mut h, Key::Escape);
    let paused = h.state().panel.demo_at().expect("paused, not ended");
    assert!(holds(&mut h, 10), "Escape paused it");
    key(&mut h, Key::Space);
    assert!(h.state().panel.demo_at() > Some(paused), "Space played it on");
}

#[test]
fn a_start_action_clicked_during_the_loop_lands_and_pauses_it() {
    let mut h = demo();
    step_to(&mut h, Micros::new(1_000_000));
    h.get_by_label("Import a file").click();
    h.step();
    assert_eq!(take_start(&h.ctx, |_| true), Some(Start::ImportFile), "the click reached the app");
    h.step();
    assert!(holds(&mut h, 10), "paused");
}

#[test]
fn a_move_to_another_empty_session_keeps_the_loop() {
    let (mut h, commands) = demo_over();
    step_to(&mut h, Micros::new(1_000_000));
    let served = commands.served();
    let cx = CallContext::local();
    let name = MaxLen::<String, SESSION_NAME_MAX>::new("bench B".to_owned()).expect("a short name");
    let b = futures_lite::future::block_on(served.session().new(&cx, name)).expect("room for one more");
    futures_lite::future::block_on(served.session().attach(&cx, b)).expect("an open session");
    h.step();
    let at = h.state().panel.demo_at();
    h.step();
    h.step();
    assert!(h.state().panel.demo_at() > at, "the new session is empty too: the loop goes on");
}

/// Stop puts the loop back to its start, paused or playing, and holds it there; Play then plays it from its start.
#[test]
fn stop_then_play_replays_the_loop_from_its_start() {
    let mut h = demo();
    step_to(&mut h, Micros::new(20_000_000));
    assert!(!lane_shows(&h), "a later scene shows");
    pause(&mut h);
    h.get_by_label("Stop").click();
    h.step();
    h.step();
    assert_eq!(h.state().panel.demo_at(), Some(Micros::new(0)), "back at the loop's start");
    assert!(lane_shows(&h), "its first scene shows");
    assert!(holds(&mut h, 10), "held there until Play");
    plays_on_from(&mut h, Micros::new(0));

    step_to(&mut h, Micros::new(1_000_000));
    h.get_by_label("Stop").click();
    h.step();
    h.step();
    assert_eq!(h.state().panel.demo_at(), Some(Micros::new(0)), "Stop while playing goes back too");
    assert!(holds(&mut h, 10), "and holds");
}

/// While the view follows the recording, the newest time stands at 80% of its width.
#[test]
fn the_loop_follows_the_recording_at_four_fifths_of_the_view() {
    let mut h = demo();
    step_to(&mut h, Micros::new(4_000_000));
    let place = h.state().panel.demo_place().expect("a scene shows");
    assert!((place - 0.8).abs() < 0.05, "the newest time at {place}");
}

/// The labels of the start card's buttons.
const ACTIONS: [&str; 6] = [
    "Record an input",
    "Connect a device",
    "Open a project",
    "Import a file",
    "Try the demo",
    "Try the robot demo",
];

/// Opens a timeline beside the first; the demo records on, so nothing waits for its reads.
fn open_second(h: &mut Harness<'_, State>) {
    let mut side = Side::Timeline(Box::default());
    side.widget().init(&h.state().cx);
    h.state_mut().side = Some(side);
    h.run_steps(2);
}

/// Two timelines side by side over an empty session, the demo loop allowed.
fn demo_in_two() -> Harness<'static, State> {
    let mut h = demo_sized(WIDE).0;
    open_second(&mut h);
    h
}

/// The timeline beside the first.
fn second(s: &State) -> &TimelinePanel {
    match &s.side {
        Some(Side::Timeline(timeline)) => timeline,
        _ => panic!("a second timeline beside the first"),
    }
}

/// The pixels of the window's right half, where the second timeline is.
fn right_half(h: &mut Harness<'_, State>) -> Vec<u8> {
    let image = h.render().expect("the window renders");
    let row = 4 * image.width() as usize;
    image.as_raw().chunks_exact(row).flat_map(|row| row.iter().skip(row.len() / 2)).copied().collect()
}

#[test]
fn two_timelines_of_an_empty_session_show_one_demo_and_one_card() {
    let mut h = demo_in_two();
    step_to(&mut h, Micros::new(1_000_000));
    assert_eq!(second(h.state()).demo_at(), None, "the second plays no demo");
    assert_eq!(h.query_all_by_label(DEMO_TITLE).count(), 1, "one start card");
    assert_eq!(h.query_all_by_label(ELSEWHERE).count(), 1, "the second says what it will show");
    for label in ACTIONS {
        assert_eq!(h.query_all_by_label(label).count(), 1, "{label} once");
    }

    let (at, still) = (h.state().panel.demo_at(), right_half(&mut h));
    for _ in 0..5 {
        h.step();
        assert!(right_half(&mut h) == still, "the second timeline stays still");
    }
    assert!(h.state().panel.demo_at() > at, "while the demo plays in the first");
    h.snapshot_options("demo_two_timelines", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_demo_goes_on_in_the_other_timeline_once_its_own_closes() {
    let mut h = demo_in_two();
    step_to(&mut h, Micros::new(20_000_000));
    let at = h.state().panel.demo_at().expect("the demo plays in the first");
    let Some(Side::Timeline(other)) = h.state_mut().side.take() else {
        panic!("a second timeline beside the first")
    };
    h.state_mut().panel = *other;
    until(&mut h, "the demo in the other", |h| h.state().panel.demo_at().is_some());
    let now = h.state().panel.demo_at().expect("just asked");
    assert!(now >= at && now.get() < at.get() + 500_000, "it goes on from {at:?}: {now:?}");
    assert!(sound_shows(&h), "in the scene it was in");

    // a paused one is handed on paused
    open_second(&mut h);
    h.key_press(Key::Escape);
    h.run_steps(2);
    let held = h.state().panel.demo_at();
    let Some(Side::Timeline(other)) = h.state_mut().side.take() else {
        panic!("a second timeline beside the first")
    };
    h.state_mut().panel = *other;
    h.run_steps(20);
    assert_eq!(h.state().panel.demo_at(), held, "held where it was");
}

#[test]
fn the_bottom_bar_drives_the_demo_while_the_other_timeline_is_active() {
    let mut h = demo_in_two();
    h.state_mut().bar = true;
    h.run_steps(2);
    press_with(&mut h, pos2(WIDE[0] * 0.75, 300.0), true, PointerButton::Primary);
    press_with(&mut h, pos2(WIDE[0] * 0.75, 300.0), false, PointerButton::Primary);
    h.run_steps(3);
    let held = h.state().panel.demo_at().expect("a click pauses the demo");
    h.run_steps(5);
    assert_eq!(h.state().panel.demo_at(), Some(held), "paused");
    // the bar's button is the lowest one: each timeline has its own bar above it
    let bar = h
        .query_all_by_label(THROUGH)
        .max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the bar's play to the end")
        .rect();
    press_with(&mut h, bar.center(), true, PointerButton::Primary);
    press_with(&mut h, bar.center(), false, PointerButton::Primary);
    h.run_steps(5);
    assert!(h.state().panel.demo_at() > Some(held), "the bar plays it on");
}

/// With less height the start card leaves out its text, then sets its buttons side by side, in two lines where one is too
/// wide for the lanes, then keeps its title alone.
/// No part of it leaves the lanes.
#[test]
fn the_start_card_stays_inside_the_lanes_at_every_height() {
    let mut h = demo();
    let text = "Record an input, such as a microphone";
    let mut seen = Vec::new();
    for height in (120..=800).rev().step_by(20) {
        h.set_size(egui::vec2(SIZE[0], height as f32));
        h.run_steps(3);
        // the timeline's own bar is under its lanes, the transport in it
        let bar = h
            .query_all_by_label("Play")
            .chain(h.query_all_by_label("Pause"))
            .next()
            .expect("the transport")
            .rect();
        let count = |label: &str| {
            let rects: Vec<_> = h.query_all_by_label_contains(label).map(|node| node.rect()).collect();
            for rect in &rects {
                assert!(rect.max.y <= bar.min.y, "{label} at {rect:?} runs over the bar at {bar:?}, {height} high");
            }
            rects
        };
        let (titles, texts) = (count(DEMO_TITLE).len(), count(text).len());
        let buttons: Vec<_> = ACTIONS.iter().flat_map(|label| count(label).into_iter().take(1)).collect();
        let lines = buttons.windows(2).filter(|two| matches!(two, [a, b] if a.min.y != b.min.y)).count();
        let in_a_row = buttons.len() == ACTIONS.len() && lines <= 1;
        let form = (
            titles,
            texts,
            if in_a_row {
                "row"
            } else if buttons.is_empty() {
                "none"
            } else {
                "stack"
            },
        );
        if seen.last() != Some(&form) {
            seen.push(form);
        }
    }
    let forms = [(1, 1, "stack"), (1, 0, "stack"), (1, 0, "row"), (1, 0, "none")];
    assert!(seen.starts_with(&forms), "text, then stack, then row go first: {seen:?}");
}

/// The longest a frame of the loop takes on the UI's thread: past it the person sees it stop.
const FRAME_MAX: Duration = Duration::from_millis(50);

/// The loop's scenes at 60 frames a second in a window as wide as a laptop's: each frame's time into the loop and how
/// long it took.
fn frames_of_the_loop() -> Vec<(Micros<u32>, Duration)> {
    let (mut h, _) = demo_unstarted([1_672.0, 557.0], 1.0 / 60.0);
    let mut frames = Vec::new();
    loop {
        if frames.len() == 1 {
            with_xy(&mut h);
        }
        let start = Instant::now();
        h.step();
        let took = start.elapsed();
        let at = h.state().panel.demo_at().unwrap_or(Micros::new(0));
        frames.push((at, took));
        if at >= Micros::new(57_500_000) {
            return frames;
        }
    }
}

/// The loop played twice, the faster of each frame's two runs held to the bound: what else the PC did then slows one
/// run, the loop's own work both.
#[test]
#[cfg_attr(debug_assertions, ignore = "times frames: run it with --release")]
fn no_frame_of_the_loop_takes_longer_than_its_bound() {
    let (first, second) = (frames_of_the_loop(), frames_of_the_loop());
    assert_eq!(first.len(), second.len(), "the same frames both times");
    let mut frames: Vec<_> = first.iter().zip(&second).map(|(a, b)| (a.1.min(b.1), a.0)).collect();
    frames.sort_unstable_by(|a, b| b.cmp(a));
    assert!(frames[0].0 < FRAME_MAX, "a frame {:?} into the loop took {:?}", frames[0].1, frames[0].0);
}
