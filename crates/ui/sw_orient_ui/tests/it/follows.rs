//! Which time the view shows, in its window and in one of its own, and what it says where the track has no value.

use crate::bench::{is_at, on_lane, put_playhead, recorded, window};
use core::time::Duration;
use egui::ViewportId;
use im_promise::{Runtime, Settings, Wake};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use sw_across::{Across, Joined};
use sw_orient_ui::OrientationWidget;
use sw_panel_testkit::{Bench, shows, texts, until};
use ve_widget::Widget as _;
use ve_widget::context::Context;

/// A point over the view, not over a lane.
const OFF_THE_LANES: egui::Pos2 = egui::pos2(900.0, 480.0);

#[test]
fn the_model_turns_with_the_pointer_over_the_lane_in_the_same_frame() {
    let (bench, imu) = recorded();
    let mut h = window(&bench, OrientationWidget::on(imu));
    assert_eq!(h.state().view.turned(), None, "nothing says a time yet");
    assert!(shows(&h, "wxyz, body to world, Z up"), "{:?}", texts(&h));
    for at in [1_500, 2_500, 4_200] {
        let pointer = on_lane(&h, imu, at);
        h.hover_at(pointer);
        h.step();
        let turned = h.state().view.turned();
        assert!(is_at(turned, at), "at {at}: {turned:?}");
        assert!(shows(&h, "at the pointer"), "{:?}", texts(&h));
    }
}

#[test]
fn off_the_lane_the_model_stands_as_at_the_playhead() {
    let (bench, imu) = recorded();
    let mut h = window(&bench, OrientationWidget::on(imu));
    put_playhead(&bench, 2_000);
    until(&mut h, "the turn at the playhead", |h| is_at(h.state().view.turned(), 2_000));
    assert!(shows(&h, "at the playhead"), "{:?}", texts(&h));
    let pointer = on_lane(&h, imu, 4_000);
    h.hover_at(pointer);
    h.step();
    assert!(is_at(h.state().view.turned(), 4_000), "the pointer goes first");
    h.hover_at(OFF_THE_LANES);
    until(&mut h, "the playhead again", |h| is_at(h.state().view.turned(), 2_000));
}

#[test]
fn in_a_gap_and_outside_the_recording_no_model_is_drawn_and_the_view_says_why() {
    let (bench, imu) = recorded();
    let mut h = window(&bench, OrientationWidget::on(imu));
    let pointer = on_lane(&h, imu, 2_900);
    h.hover_at(pointer);
    h.step();
    assert!(is_at(h.state().view.turned(), 2_900));
    let pointer = on_lane(&h, imu, 3_250);
    h.hover_at(pointer);
    h.step();
    assert_eq!(h.state().view.turned(), None, "no old turn in the gap");
    assert!(shows(&h, "gap: samples are missing here"), "{:?}", texts(&h));
    assert!(!shows(&h, " old"), "no age without a value: {:?}", texts(&h));

    h.hover_at(OFF_THE_LANES);
    for (at, why) in [
        (500, "no value: the first sample comes later"),
        (5_500, "no value: the recording ended before"),
    ] {
        put_playhead(&bench, at);
        until(&mut h, why, |h| shows(h, why));
        assert_eq!(h.state().view.turned(), None, "no old turn at {at}");
    }
}

/// More frames than a window draws of its own until it rests.
const FRAMES_MAX: usize = 120;

/// An OS window with the view alone.
struct Popped {
    ctx: egui::Context,
    cx: Context,
    view: OrientationWidget,
    /// How often the window was woken.
    woken: Arc<AtomicU32>,
    _joined: Joined,
}

impl Popped {
    /// The window of `view`, which shares with the one of `beside`.
    fn beside(beside: &egui::Context, bench: &Bench, view: OrientationWidget) -> Self {
        let ctx = egui::Context::default();
        let joined = Across::of(beside).join(&ctx);
        let woken = Arc::new(AtomicU32::new(0));
        let count = Arc::clone(&woken);
        ctx.set_request_repaint_callback(move |asked| {
            if asked.viewport_id == ViewportId::ROOT {
                count.fetch_add(1, Ordering::Relaxed);
            }
        });
        let (runtime, _calls) = Runtime::manual(Wake::None, Settings::default());
        let cx = sw_panels::context(bench.commands.clone(), runtime, (ctx.clone(), None));
        let mut popped = Self { ctx, cx, view, woken, _joined: joined };
        popped.view.init(&popped.cx);
        popped.rest();
        popped
    }

    /// Draws until it asks for no frame of its own: a window that will draw anyway is not woken again.
    fn rest(&mut self) {
        let is_at_rest = (0..FRAMES_MAX).any(|_| !self.draw().is_zero());
        assert!(is_at_rest, "the window draws without an end");
    }

    /// Draws a frame, and tells how long it may wait for the next.
    fn draw(&mut self) -> Duration {
        let room = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(500.0, 400.0));
        let input = egui::RawInput { screen_rect: Some(room), ..egui::RawInput::default() };
        let (view, cx) = (&mut self.view, &self.cx);
        let mut out = self.ctx.run_ui(input, |ui| {
            view.logic(cx);
            view.ui(ui, cx, egui::Id::unique("popped"));
        });
        out.textures_delta.clear();
        out.viewport_output.get(&ViewportId::ROOT).map_or(Duration::MAX, |root| root.repaint_delay)
    }

    fn woken(&self) -> u32 {
        self.woken.load(Ordering::Relaxed)
    }
}

#[test]
fn a_view_in_a_window_of_its_own_turns_with_the_pointer_over_the_lane() {
    let (bench, imu) = recorded();
    let mut h = window(&bench, OrientationWidget::on(imu));
    let mut popped = Popped::beside(&h.ctx, &bench, OrientationWidget::on(imu));
    assert_eq!(popped.view.turned(), None);
    for at in [1_500, 4_200] {
        let (pointer, before) = (on_lane(&h, imu, at), popped.woken());
        h.hover_at(pointer);
        until(&mut h, "the other window woken by the pointer over the lane", |_| popped.woken() > before);
        popped.rest();
        let turned = popped.view.turned();
        assert!(is_at(turned, at), "at {at}: {turned:?}");
    }
}
