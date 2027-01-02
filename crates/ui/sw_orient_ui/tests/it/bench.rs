//! The sensor, and a window with the timeline on the left and the view on the right.

use core::num::{NonZeroU16, NonZeroU32};
use egui::{Id, Pos2, Rect, UiBuilder, pos2, vec2};
use egui_kittest::Harness;
use eventfull_view::LayoutOwned;
use eventfull_view::icons::LaneForm;
use futures_lite::future::block_on;
use im_promise::{Runtime, Settings, Wake};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Session as _, ViewLayoutOwned};
use sw_api::sw_view_api::View as _;
use sw_api_types::{CursorId, SessionTime, TrackId, TrackRef};
use sw_capture::{SeriesTrack, Tick, TickSpan, TrackHints};
use sw_orient_ui::OrientationWidget;
use sw_panel_testkit::{Bench, HeldClock};
use sw_timeline_ui::TimelinePanel;
use ve_widget::Widget as _;
use ve_widget::context::Context;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::Nanos;
use ww_tape::{Element, Magnitude};

pub(crate) const MILLISECOND: i64 = 1_000_000;
/// Samples a second of the sensor.
const RATE: i64 = 100;
/// When the sensor starts, when its samples stop coming, when they come again and when it ends, in milliseconds.
const STARTS: i64 = 1_000;
const LOST: i64 = 3_000;
const BACK: i64 = 3_500;
const ENDS: i64 = 5_000;
/// The time of the session, in milliseconds.
const NOW: i64 = 6_000;
/// How far a drawn turn may be from the one of a time: what a point of the lane and a sample cover.
pub(crate) const NEAR: f32 = 0.03;
const SIZE: egui::Vec2 = vec2(1_200.0, 500.0);

/// The turn of the sensor at `milliseconds`, as w, x, y and z.
pub(crate) fn turn_at(milliseconds: i64) -> [f32; 4] {
    let half = core::f64::consts::PI * (milliseconds - STARTS) as f64 / (ENDS - STARTS) as f64;
    [half.cos() as f32, 0.0, 0.0, half.sin() as f32]
}

/// Whether `turned` is the turn of the sensor at `milliseconds`.
pub(crate) fn is_at(turned: Option<[f32; 4]>, milliseconds: i64) -> bool {
    turned.is_some_and(|turned| turned.iter().zip(turn_at(milliseconds)).all(|(part, wanted)| (part - wanted).abs() < NEAR))
}

/// A session with the sensor on the track `imu`, whose numbers the project keeps as a quaternion.
pub(crate) fn recorded() -> (Bench, TrackRef) {
    let bench = Bench::start_on_clock(Arc::new(HeldClock::at(Nanos::new(NOW * MILLISECOND))));
    let captures = bench.commands.captures();
    let mut capture = captures.begin(1).expect("a run");
    let shape = SeriesTrack {
        label: "imu",
        dimensions: &[],
        channels: NonZeroU16::new(4).expect("not 0"),
        element: Element::F32,
        rate: NonZeroU32::new(RATE as u32).expect("not 0"),
        scale: Magnitude::ONE,
    };
    let tick = |milliseconds: i64| Tick(milliseconds * MILLISECOND);
    let (track, mut series) = capture.add_series(&shape, tick(STARTS), TrackHints::default()).expect("a track");
    let samples = |from: i64, to: i64| -> Vec<f32> { (from..to).step_by((1_000 / RATE) as usize).flat_map(turn_at).collect() };
    series.push_samples(&samples(STARTS, LOST)).expect("written");
    series.gap(tick(BACK)).expect("a gap");
    series.push_samples(&samples(BACK, ENDS)).expect("written");
    drop(series);
    let run = capture.id();
    capture.close().expect("closed");
    let span = TickSpan::new(tick(STARTS), tick(ENDS)).expect("in order");
    captures.show_over(run, &[track], (captures.clock().key(), span)).expect("shown");
    sw_turns::keep(captures.store(), captures.actor(), track, sw_turns::wxyz()).expect("kept");
    (bench, TrackRef { run, track })
}

/// The lanes of `tracks` draw icons, as a person chooses in their menus: a lane left as its kind draws lines and no model.
fn draw_icons(bench: &Bench, tracks: [TrackId; 2]) {
    let mut layout = LayoutOwned::new("session");
    for track in tracks {
        layout.lane_mut(track).form = LaneForm::Icons;
    }
    let bytes = layout.to_ww_bytes_owned().expect("encodes");
    let layout = ViewLayoutOwned { bytes: MaxLen::new(bytes).expect("a small layout") };
    let served = bench.commands.clone().served();
    block_on(served.session().set_layout(&CallContext::local(), layout)).expect("kept");
}

/// A session with two sensors of one label on two devices, both of which turn alike, each drawn as icons on its lane.
pub(crate) fn twins() -> (Bench, [TrackRef; 2]) {
    let bench = Bench::start_on_clock(Arc::new(HeldClock::at(Nanos::new(NOW * MILLISECOND))));
    let captures = bench.commands.captures();
    let mut capture = captures.begin(1).expect("a run");
    let tick = |milliseconds: i64| Tick(milliseconds * MILLISECOND);
    let samples: Vec<f32> = (STARTS..ENDS).step_by((1_000 / RATE) as usize).flat_map(turn_at).collect();
    let tracks = ["left", "right"].map(|device| {
        let shape = SeriesTrack {
            label: "imu",
            dimensions: &[("device", device)],
            channels: NonZeroU16::new(4).expect("not 0"),
            element: Element::F32,
            rate: NonZeroU32::new(RATE as u32).expect("not 0"),
            scale: Magnitude::ONE,
        };
        let (track, mut series) = capture.add_series(&shape, tick(STARTS), TrackHints::default()).expect("a track");
        series.push_samples(&samples).expect("written");
        track
    });
    let run = capture.id();
    capture.close().expect("closed");
    let span = TickSpan::new(tick(STARTS), tick(ENDS)).expect("in order");
    captures.show_over(run, &tracks, (captures.clock().key(), span)).expect("shown");
    for track in tracks {
        sw_turns::keep(captures.store(), captures.actor(), track, sw_turns::wxyz()).expect("kept");
    }
    draw_icons(&bench, tracks);
    (bench, tracks.map(|track| TrackRef { run, track }))
}

/// A session with a tumbling sensor whose numbers nobody gave a meaning, `imu`, and the accelerometer beside it.
pub(crate) fn sensed() -> (Bench, TrackRef) {
    let bench = Bench::start_on_clock(Arc::new(HeldClock::at(Nanos::new(NOW * MILLISECOND))));
    let captures = bench.commands.captures();
    let mut capture = captures.begin(1).expect("a run");
    let tick = |milliseconds: i64| Tick(milliseconds * MILLISECOND);
    let times = || (STARTS..ENDS).step_by((1_000 / RATE) as usize).map(|at| (at - STARTS) as f64 / 500.0);
    let turns: Vec<f32> = times().flat_map(|at| tumbling(at).0).map(|part| part as f32).collect();
    let ups: Vec<f32> = times().flat_map(|at| tumbling(at).1).map(|part| part as f32).collect();
    let mut tracks = Vec::new();
    for (label, channels, samples) in [("imu", 4, turns), ("accel", 3, ups)] {
        let shape = SeriesTrack {
            label,
            dimensions: &[],
            channels: NonZeroU16::new(channels).expect("not 0"),
            element: Element::F32,
            rate: NonZeroU32::new(RATE as u32).expect("not 0"),
            scale: Magnitude::ONE,
        };
        let (track, mut series) = capture.add_series(&shape, tick(STARTS), TrackHints::default()).expect("a track");
        series.push_samples(&samples).expect("written");
        tracks.push(track);
    }
    let run = capture.id();
    capture.close().expect("closed");
    let span = TickSpan::new(tick(STARTS), tick(ENDS)).expect("in order");
    captures.show_over(run, &tracks, (captures.clock().key(), span)).expect("shown");
    (bench, TrackRef { run, track: tracks[0] })
}

/// The turn of a sensor at `seconds` as w, x, y and z, tilted both ways and turned, and the up it measures in its own axes.
fn tumbling(seconds: f64) -> ([f64; 4], [f64; 3]) {
    let (roll, pitch, yaw) = ((0.9 * seconds).sin(), 0.8 * (0.7 * seconds + 1.0).sin(), 1.5 * (0.5 * seconds).sin());
    let ((sr, cr), (sp, cp), (sy, cy)) = ((roll / 2.0).sin_cos(), (pitch / 2.0).sin_cos(), (yaw / 2.0).sin_cos());
    // the roll first, then the pitch, then the yaw
    let (w, x, y, z) = (cp * cr, cp * sr, sp * cr, -sp * sr);
    let turn = [cy * w - sy * z, cy * x - sy * y, cy * y + sy * x, cy * z + sy * w];
    (turn, [-pitch.sin(), roll.sin() * pitch.cos(), roll.cos() * pitch.cos()])
}

/// What a window holds.
pub(crate) struct State {
    pub(crate) timeline: TimelinePanel,
    pub(crate) view: OrientationWidget,
    cx: Context,
}

pub(crate) type Window = Harness<'static, State>;

/// The timeline of `bench` with `view` beside it, once the lanes are drawn.
pub(crate) fn window(bench: &Bench, view: OrientationWidget) -> Window {
    let (builder, render_state) = eventfull_headless::gpu_harness();
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let mut calls = sw_ui_testkit::Calls::new(manual);
    // made in the first frame: the widgets' context holds the egui context that draws them, as in the app
    let mut shared = Some((bench.commands.clone(), runtime, render_state));
    let draw = move |ui: &mut egui::Ui, state: &mut State| {
        if let Some((commands, runtime, render_state)) = shared.take() {
            state.cx = sw_panels::context(commands, runtime, (ui.ctx().clone(), Some(render_state)));
            state.timeline.init(&state.cx);
            state.view.init(&state.cx);
        }
        calls.frame(ui.ctx());
        let (left, right) = ui.max_rect().split_left_right_at_fraction(0.5);
        state.timeline.logic(&state.cx);
        let mut room = |rect: Rect, id: &str| ui.new_child(UiBuilder::new().id_salt(id.to_owned()).max_rect(rect));
        let (mut lanes, mut large) = (room(left, "lanes"), room(right, "large"));
        state.timeline.ui(&mut lanes, &state.cx, Id::unique("timeline"));
        state.view.logic(&state.cx);
        state.view.ui(&mut large, &state.cx, Id::unique("orientation"));
    };
    let state = State {
        timeline: TimelinePanel::default(),
        view,
        cx: Context::new(Box::new(())),
    };
    let mut h = builder.with_context_setup(ve_theme::setup).with_size(SIZE).build_ui_state(draw, state);
    sw_panel_testkit::until(&mut h, "the lanes", |h| h.state().timeline.settled());
    h.step();
    h
}

/// The point of the lane of `track` at `milliseconds`.
pub(crate) fn on_lane(h: &Window, track: TrackRef, milliseconds: i64) -> Pos2 {
    let lane = h.state().timeline.lane_rect(track.track).expect("the lane is on screen");
    let mut across = (lane.left() as i32 + 1..lane.right() as i32).map(|x| pos2(x as f32, lane.center().y));
    let is_past = |at: &Pos2| sw_timeline_ui::time_at(&h.ctx, *at).is_some_and(|time| time.raw() >= milliseconds * MILLISECOND);
    across.find(is_past).expect("the time is on screen")
}

/// The person puts the playhead to `milliseconds`.
pub(crate) fn put_playhead(bench: &Bench, milliseconds: i64) {
    let at = Some(SessionTime::new(Nanos::new(milliseconds * MILLISECOND)));
    let served = bench.commands.clone().served();
    block_on(served.view().set_cursor(&CallContext::local(), CursorId::Playhead, at)).expect("the person moves it");
}
