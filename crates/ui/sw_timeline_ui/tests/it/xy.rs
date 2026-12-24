//! A series lane's menu offers Analyse ▸ XY with ▸ each other channel of its run: it opens the XY view bound to the
//! pair (TL-262). The view draws the first channel across and the second up, and shares the timeline's view context: a
//! click on the path puts the cursor at that sample's time, on the session's clock. While its run records, a frame reads
//! only the samples written since the last (eventfull's TL-271). The view keeps its phosphor look as a layout saves it.

use crate::session::TestSession;
use crate::sound::{opened_at, opened_channels, person_at_held};
use crate::views::{beside, click, opened_from, shared};
use crate::{Side, State, harness_of, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use eventfull_time::ClockKey;
use futures_lite::future::block_on;
use std::f64::consts::TAU;
use std::num::{NonZeroU16, NonZeroU32};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api::sw_layouts_api::{Layouts as _, XyGrid, XyModulation, XyScreen, XyTube};
use sw_api_types::{SeriesChannel, TrackPair};
use sw_capture::eventfull_store::SeriesWriter;
use sw_capture::{Capture, SeriesTrack, Tick, TrackHints};
use sw_timeline_ui::{TimelinePanel, XY_VIEW, XyWidget};
use ve_widget::Widget;
use wire_weaver::CallContext;
use ww_si::{Magnitude, Nanos, Percent};
use ww_tape::Element;

/// The clip's rate, in frames a second.
const RATE: u32 = 8_000;
/// The clip's frames: one turn of the circle, a quarter of a second.
const FRAMES: u32 = 2_000;
/// Where the clip starts on the session's clock: its own clock counts from its start.
const START_NS: i64 = 1_000_000_000;
/// The sample the test clicks: a quarter turn, at the circle's top.
const CLICKED: u32 = 500;

/// The timeline over a stereo clip at [START_NS] whose left channel is a cosine and right a sine, one turn: the
/// window, the session and the pair of its channels.
fn circle(dir: &std::path::Path) -> (Harness<'static, State>, TestSession, TrackPair) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let level = |turns: f64| (f64::from(i16::MAX) * 0.8 * turns).round() as i64;
    let frames: Vec<i64> = (0..FRAMES)
        .flat_map(|n| {
            let angle = TAU * f64::from(n) / f64::from(FRAMES);
            [level(angle.cos()), level(angle.sin())]
        })
        .collect();
    let track = opened_channels(&commands, dir, (RATE, 2), &frames, Nanos::new(START_NS));
    let run = commands
        .captures()
        .store()
        .snapshot()
        .expect("a snapshot")
        .closed
        .first()
        .copied()
        .expect("the clip's run");
    let channel = |channel| SeriesChannel { run, track, channel };
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    (h, commands, TrackPair { x: channel(0), y: channel(1) })
}

fn xy<'h>(h: &'h Harness<'_, State>) -> &'h XyWidget {
    match &h.state().side {
        Some(Side::Xy(xy)) => xy,
        _ => panic!("an XY view beside the timeline"),
    }
}

#[test]
fn analyse_xy_with_draws_a_stereo_clips_channels_as_a_circle_and_a_click_moves_the_cursor() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, pair) = circle(dir.path());
    let right = format!("{} · channel 2", sw_sound::LABEL);
    let menu = ["XY with", right.as_str()];
    opened_from(&mut h, &commands, (pair.x.track, &menu), (XY_VIEW, "XY view"), &WidgetSourceOwned::Pair(pair));

    beside(&mut h, Side::Xy(Box::new(XyWidget::on(pair))));
    assert_eq!(xy(&h).error(), None);
    let layer = xy(&h).path().expect("the path read");
    assert_eq!(layer.name, format!("{0} · channel 1 against {0} · channel 2", sw_sound::LABEL));
    assert_eq!(layer.path.len(), FRAMES as usize, "a point per frame");
    let top = layer.path.point(CLICKED as usize).expect("the clicked sample");
    assert!(top[0].abs() < 0.01 && top[1] > 0.7, "a quarter turn is the circle's top: {top:?}");
    h.snapshot_options("xy_circle", &sw_ui_testkit::snapshot_options());

    let at = xy(&h).screen_of(CLICKED as usize).expect("drawn");
    click(&mut h, at);
    let at_ns = START_NS + i64::from(CLICKED) * 1_000_000_000 / i64::from(RATE);
    assert_eq!(
        shared(&h, &commands).cursor.map(|tick| tick.0),
        Some(at_ns),
        "the sample's time on the session's clock"
    );
}

/// Whether the view's switch `label` is on.
pub(crate) fn switched_on(h: &Harness<'_, State>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

/// Whether the view's Phosphor switch is on.
pub(crate) fn phosphor_on(h: &Harness<'_, State>) -> bool {
    switched_on(h, "Phosphor")
}

#[test]
fn the_phosphor_switch_and_its_persistence_come_back_as_the_view_opens_again() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, pair) = circle(dir.path());
    beside(&mut h, Side::Xy(Box::new(XyWidget::on(pair))));
    assert!(!h.get_by_label("Phosphor").accesskit_node().is_disabled(), "the window draws with wgpu");
    assert!(!phosphor_on(&h), "lines at first");
    h.get_by_label("Phosphor").click();
    h.run_steps(2);
    assert!(phosphor_on(&h), "switched on");
    h.snapshot_options("xy_circle_phosphor", &sw_ui_testkit::snapshot_options());
    h.get_by_label("For ever").click();
    h.run_steps(2);
    h.get_by_label("1 s").click();
    h.run_steps(2);

    // as a layout keeps it and brings it back
    let open: &dyn Widget = xy(&h);
    let saved = serde_json::to_value(open).expect("saved");
    assert_eq!(saved["look"], serde_json::json!({"phosphor": true, "persistence_ns": 1_000_000_000}));
    let mut earlier = saved.clone();
    let again: XyWidget = serde_json::from_value(saved).expect("read back");
    beside(&mut h, Side::Xy(Box::new(again)));
    assert!(phosphor_on(&h), "still on");
    assert!(h.query_by_label("1 s").is_some(), "the persistence chosen");

    earlier.as_object_mut().expect("fields").remove("look");
    let again: XyWidget = serde_json::from_value(earlier).expect("a view saved without a look");
    beside(&mut h, Side::Xy(Box::new(again)));
    assert_eq!(xy(&h).error(), None);
    assert!(!phosphor_on(&h), "lines, as it drew then");
}

/// The look of the view beside the timeline as a layout saves it.
fn saved_look(h: &Harness<'_, State>) -> serde_json::Value {
    let open: &dyn Widget = xy(h);
    serde_json::to_value(open).expect("saved")["look"].take()
}

#[test]
fn commands_choose_the_tube_and_the_grid_of_an_open_view_and_its_layout_keeps_them() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, pair) = circle(dir.path());
    beside(&mut h, Side::Xy(Box::new(XyWidget::on(pair))));
    assert!(!phosphor_on(&h), "lines at first");

    let served = commands.clone().served();
    let layouts = served.layouts();
    let cx = CallContext::local();
    block_on(layouts.set_xy_tube(&cx, pair, XyTube::P1)).expect("an open view");
    h.run_steps(2);
    assert!(phosphor_on(&h), "a tube draws as phosphor");
    let look = saved_look(&h);
    assert_eq!(look["phosphor"], true);
    assert_eq!(look["tube"], "p1");
    assert!(look["persistence_ns"].is_u64(), "it glows as long as the tube does: {look}");

    let grid = XyGrid::Constellation { modulation: XyModulation::Qam16 };
    block_on(layouts.set_xy_grid(&cx, pair, grid, Percent::new(80))).expect("an open view");
    h.run_steps(2);
    let look = saved_look(&h);
    assert_eq!(look["tube"], "p1", "the tube stays");
    let grid = serde_json::json!({"kind": "constellation", "strength": 80, "modulation": "qam16"});
    assert_eq!(look["grid"], grid);

    block_on(layouts.set_xy_tube(&cx, pair, XyTube::Lines)).expect("an open view");
    h.run_steps(2);
    assert!(!phosphor_on(&h), "lines again");
    assert_eq!(saved_look(&h)["grid"], grid, "over the same grid");
}

#[test]
fn commands_choose_the_screen_and_the_selection_s_outline_and_the_layout_keeps_them() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, pair) = circle(dir.path());
    beside(&mut h, Side::Xy(Box::new(XyWidget::on(pair))));
    assert!(switched_on(&h, "Selection"), "outlined at first");

    let served = commands.clone().served();
    let layouts = served.layouts();
    let cx = CallContext::local();
    block_on(layouts.set_xy_screen(&cx, pair, XyScreen::BlueFilter, Percent::new(50))).expect("an open view");
    block_on(layouts.set_xy_selection(&cx, pair, false)).expect("an open view");
    h.run_steps(2);
    assert!(!switched_on(&h, "Selection"), "the switch follows the command");
    let look = saved_look(&h);
    assert_eq!(
        (&look["screen"], &look["glass"], &look["selection"]),
        (&"blue_filter".into(), &50.into(), &false.into())
    );

    h.get_by_label("Selection").click();
    h.run_steps(2);
    let look = saved_look(&h);
    assert_eq!((look.get("selection"), &look["screen"]), (None, &"blue_filter".into()), "on is as at first");
}

/// Two tracks of a run being written, drawn against each other.
pub(crate) struct Growing {
    pub(crate) capture: Capture,
    pub(crate) x: SeriesWriter,
    pub(crate) y: SeriesWriter,
    pub(crate) pair: TrackPair,
}

/// The two tracks of `capture`, no sample written yet.
pub(crate) fn growing(mut capture: Capture) -> Growing {
    let mut add = |label| {
        let shape = SeriesTrack {
            label,
            dimensions: &[],
            channels: NonZeroU16::MIN,
            element: Element::F32,
            rate: NonZeroU32::new(RATE).expect("not 0"),
            scale: Magnitude::ONE,
        };
        capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track")
    };
    let ((x_track, x), (y_track, y)) = (add("across"), add("up"));
    let channel = |track| SeriesChannel { run: capture.id(), track, channel: 0 };
    let pair = TrackPair { x: channel(x_track), y: channel(y_track) };
    Growing { capture, x, y, pair }
}

/// Samples `range` of the circle, as `part` takes them of the angle.
fn arc(range: std::ops::Range<u32>, part: impl Fn(f32) -> f32) -> Vec<f32> {
    range.map(|n| part(std::f32::consts::TAU * n as f32 / FRAMES as f32)).collect()
}

/// The points of the view beside the timeline, and what the last frame traced: paths whole, and samples added.
fn drawn(h: &Harness<'_, State>) -> (usize, usize, usize) {
    let cost = xy(h).cost().expect("drawn");
    (xy(h).path().expect("the path read").path.len(), cost.traced_whole, cost.traced_on)
}

/// Draws the pair of `run` while it is written and after it ends; the first point's tick is `first_ns`.
fn follows(commands: &TestSession, run: Growing, first_ns: i64) {
    let Growing { capture, mut x, mut y, pair } = run;
    x.push_samples(&arc(0..1_000, f32::cos)).expect("written");
    y.push_samples(&arc(0..1_000, f32::sin)).expect("written");
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    beside(&mut h, Side::Xy(Box::new(XyWidget::on(pair))));
    assert_eq!(xy(&h).error(), None);
    assert_eq!(drawn(&h), (1_000, 0, 0), "what was written, and nothing drawn again");

    x.push_samples(&arc(1_000..1_500, f32::cos)).expect("written");
    y.push_samples(&arc(1_000..1_400, f32::sin)).expect("written");
    h.step();
    assert_eq!(drawn(&h), (1_400, 0, 400), "the next frame adds the samples both tracks have, and only those");
    y.seal().expect("sealed");
    y.push_samples(&arc(1_400..1_450, f32::sin)).expect("written");
    h.step();
    assert_eq!(drawn(&h), (1_450, 0, 50), "across a seal too");

    drop((x, y));
    capture.close().expect("closed");
    h.step();
    assert_eq!(drawn(&h), (1_500, 0, 50), "the run ended: up holds its last value for the rest");
    h.step();
    assert_eq!(drawn(&h), (1_500, 0, 0), "and is read no more");
    let path = &xy(&h).path().expect("the path read").path;
    assert_eq!(path.tick(0), Some(Tick(first_ns)), "on the session's clock");
    assert_eq!(path.pieces(), [0], "one line, not cut where a read ended");
}

#[test]
fn a_run_that_records_is_read_on_each_frame() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let run = growing(commands.captures().begin(1).expect("a run"));
    follows(&commands, run, 0);
}

#[test]
fn a_run_on_a_files_clock_is_read_on_at_its_place_in_the_session() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let captures = commands.captures();
    let file = ClockKey(0x5357_7465_7374);
    let run = growing(captures.begin_file(1, file, None).expect("a run"));
    captures.place_file(file, Tick(START_NS)).expect("placed");
    follows(&commands, run, START_NS);
}

#[test]
fn a_mono_clips_menu_offers_no_xy_and_says_why() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let samples: Vec<i64> = sw_sound_testkit::saw(16).take(FRAMES as usize).collect();
    let (commands, track) = opened_at(dir.path(), RATE, &samples);
    let mut h = harness_of(commands, TimelinePanel::default());
    settle(&mut h);
    crate::spectrogram::open_menu(&mut h, track);
    let with = h.get_by_label("XY with");
    assert!(with.accesskit_node().is_disabled(), "off: the run holds one channel");
    with.hover();
    h.run_steps(60);
    assert!(h.query_by_label_contains("No other channel").is_some(), "the reason on hover");
}
