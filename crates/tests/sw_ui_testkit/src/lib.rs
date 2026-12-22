//! The headless UI harness: a window with the app's theme, fixed build info, image snapshots.

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_fake_device as _;

mod bench;

pub use bench::{Bench, Opened, ROLE, WAIT_MAX, shows, texts, until};

use egui::{Ui, Vec2};
use egui_kittest::{Harness, SnapshotOptions};
use im_promise::Manual;
use std::sync::Arc;
use sw_commands::SettledTasks;

/// How many times a frame waits for the session's work and runs the calls that work answered, at most: each round may
/// start more work.
const SETTLE_ROUNDS_MAX: usize = 100;
/// The pixels of a snapshot that may differ: a PNG made on x86 differs from the aarch64 render by up to 2.
const SNAPSHOT_MAX_FAILED_PIXELS: usize = 4;

/// The options every image snapshot of the workspace is compared with.
#[must_use]
pub fn snapshot_options() -> SnapshotOptions {
    SnapshotOptions::new().max_failed_pixels(SNAPSHOT_MAX_FAILED_PIXELS)
}

/// A manual runtime whose clock follows the window's: each frame moves it by the time since the last frame, so a
/// retry's wait or a timer of the calls passes as frames are stepped, and settles it.
pub struct Calls {
    manual: Manual,
    last: Option<f64>,
}

impl Calls {
    /// The calls of `manual`, its clock not yet moved.
    #[must_use]
    pub fn new(manual: Manual) -> Self {
        Self { manual, last: None }
    }

    /// Moves the clock to the time of the frame `ctx` draws, then runs what is ready.
    pub fn frame(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(last) = self.last {
            self.manual.advance(std::time::Duration::from_secs_f64((now - last).max(0.0)));
        }
        self.last = Some(now);
        self.manual.settle();
    }

    /// Runs what is ready, the clock left where it is.
    pub fn settle(&self) {
        self.manual.settle();
    }

    /// [Self::settle], then waits for the session's work in `tasks` and runs the calls it answered, until none runs:
    /// a call or a piece of work a frame starts has ended by the next frame, however slow the machine.
    ///
    /// # Panics
    ///
    /// When the work still runs after 100 rounds: each round started more.
    pub fn settle_with(&self, tasks: &SettledTasks) {
        self.settle();
        for _ in 0..SETTLE_ROUNDS_MAX {
            if !tasks.busy() {
                return;
            }
            tasks.settle();
            self.settle();
        }
        // spirit-level: allow(C0005) a test harness fails its test by panicking, and work without end is a failed test
        panic!("the session's work goes on after {SETTLE_ROUNDS_MAX} rounds of a frame");
    }
}

/// A panel's harness of `size` on wgpu, drawing `state` with `ui` (such as `Panel::ui`) each frame; its promises run
/// on `manual`, moved to the frame's time and settled at the start of each frame, so what a call answers by then
/// shows in that frame.
pub fn settled<S: 'static>(size: Vec2, manual: Manual, mut ui: impl FnMut(&mut S, &mut Ui) + 'static, state: S) -> Harness<'static, S> {
    let mut calls = Calls::new(manual);
    let frame = move |frame_ui: &mut Ui, state: &mut S| {
        calls.frame(frame_ui.ctx());
        ui(state, frame_ui);
    };
    Harness::builder().with_size(size).wgpu().build_ui_state(frame, state)
}

/// [settled], and at the end of each frame [Calls::settle_with] the session's work in `tasks`: a call or a piece of
/// work a frame starts has ended by the next frame, however slow the machine.
pub fn settled_with<S: 'static>(
    size: Vec2,
    (manual, tasks): (Manual, Arc<SettledTasks>),
    mut ui: impl FnMut(&mut S, &mut Ui) + 'static,
    state: S,
) -> Harness<'static, S> {
    let mut calls = Calls::new(manual);
    let frame = move |frame_ui: &mut Ui, state: &mut S| {
        calls.frame(frame_ui.ctx());
        ui(state, frame_ui);
        calls.settle_with(&tasks);
    };
    Harness::builder().with_size(size).wgpu().build_ui_state(frame, state)
}
