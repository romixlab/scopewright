//! The timeline panel in a headless egui with wgpu: the person's power cycle of pw0 through the session's commands
//! draws as a span on the person's lane of the Who track, and an I2C transaction on its bus's lane. A sound file draws
//! as a waveform and plays on a fake sound device. The commentary lane shows the threads and posts as the person.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

mod bursts;
mod comments;
mod i2c;
mod rate;
mod record;
mod sound;
mod spectrogram;
mod uart;
mod views;

use egui::vec2;
use egui_kittest::Harness;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use sw_actors::{Actors, Settings, actor_id};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use sw_api_types::SessionTime;
use sw_commands::{Clock, Commands, Threads};
use sw_fake_device::{FakePortwright, vbus_cycle_args, vbus_cycle_path};
use sw_timeline_ui::{EventTableWidget, HistogramWidget, TimelinePanel};
use ve_widget::Widget;
use ve_widget::context::Context;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_si::{Millis, Nanos};

/// The person at the app.
const PERSON: &str = "ada";
const SIZE: [f32; 2] = [900.0, 360.0];
/// Session time when the person cycles pw0: 2 s in.
const CYCLE_AT_NS: i64 = 2_000_000_000;
/// How far the session clock moves at each reading: the cycle's span is two steps, from the gate's check to the
/// request sent to the device, and from there to its answer.
const STEP_NS: i64 = 750_000_000;
/// Where the session clock is held once the cycle is done: the view follows it.
const HELD_AT_NS: i64 = 5_000_000_000;

/// A session clock that moves [STEP_NS] at each reading after the test starts it, so the act has a width and no real
/// time decides what is drawn.
struct SteppingClock {
    now_ns: AtomicI64,
    step_ns: AtomicI64,
}

impl Clock for SteppingClock {
    fn now(&self) -> SessionTime {
        let step = self.step_ns.load(Ordering::SeqCst);
        SessionTime::new(Nanos::new(self.now_ns.fetch_add(step, Ordering::SeqCst)))
    }

    fn wall_zero(&self) -> sw_commands::Tick {
        sw_commands::Tick(0)
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.now_ns.fetch_max(at.raw(), Ordering::SeqCst);
        Box::pin(core::future::ready(()))
    }
}

struct State {
    panel: TimelinePanel,
    cx: Context,
    /// A widget beside the timeline, on the right half of the window.
    side: Option<Side>,
}

/// A widget of a track beside the timeline.
enum Side {
    Table(Box<EventTableWidget>),
    Histogram(Box<HistogramWidget>),
}

impl Side {
    fn widget(&mut self) -> &mut dyn Widget {
        match self {
            Self::Table(table) => table.as_mut(),
            Self::Histogram(histogram) => histogram.as_mut(),
        }
    }
}

/// The session with pw0 mounted, the person's cycle of it done, and the clock held after it.
fn cycled() -> Commands {
    let clock = Arc::new(SteppingClock { now_ns: AtomicI64::new(0), step_ns: AtomicI64::new(0) });
    let actors = Actors::new(PERSON, Settings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock.clone(), Arc::new(Threads), [7; 16]);
    let index = commands.mount("pw0", Arc::new(FakePortwright::new())).expect("pw0 is a role");
    let served = commands.clone().served();
    let cx = CallContext::local();
    clock.now_ns.store(CYCLE_AT_NS, Ordering::SeqCst);
    clock.step_ns.store(STEP_NS, Ordering::SeqCst);
    futures_lite::future::block_on(async {
        let slot = served.devices(&cx, index).await.expect("pw0 is there");
        let args = vbus_cycle_args(Millis::new(500)).expect("the arguments serialize");
        slot.call(&cx, &vbus_cycle_path(), args).await.expect("the cycle runs");
    });
    clock.step_ns.store(0, Ordering::SeqCst);
    clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    commands
}

fn harness(commands: Commands) -> Harness<'static, State> {
    harness_of(commands, TimelinePanel::default())
}

/// The headless window with `panel` over the session of `commands`.
fn harness_of(commands: Commands, mut panel: TimelinePanel) -> Harness<'static, State> {
    let (builder, render_state) = eventfull_headless::gpu_harness();
    let cx = sw_panels::context(commands, Some(render_state));
    panel.init(&cx);
    builder.with_size(vec2(SIZE[0], SIZE[1])).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, s: &mut State| {
            let Some(side) = &mut s.side else {
                // A pane of the app has all of its room, whatever the panel draws in it.
                ui.set_min_size(ui.available_size());
                s.panel.ui(ui, &s.cx, egui::Id::new("timeline"));
                return;
            };
            let (left, right) = ui.available_rect_before_wrap().split_left_right_at_fraction(0.5);
            ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
                ui.set_min_size(ui.available_size());
                s.panel.ui(ui, &s.cx, egui::Id::new("timeline"));
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| side.widget().ui(ui, &s.cx, egui::Id::new("side")));
        },
        State { panel, cx, side: None },
    )
}

/// Steps until the timeline drew what the store holds.
fn settle(h: &mut Harness<'_, State>) {
    for _ in 0..32 {
        h.step();
        if h.state().panel.settled() {
            h.step();
            return;
        }
    }
    panic!("the timeline did not settle: {:?}", h.state().panel.error());
}

/// command-api.md section 7, the last variant: the person's own cycle is an act on the person's lane of the Who
/// track, drawn on the timeline beside the session's other tracks.
#[test]
fn the_persons_cycle_draws_on_their_lane_of_the_who_track() {
    let commands = cycled();
    let lane = commands.who_lane(actor_id(PERSON)).expect("the person's act opened their lane");
    let mut h = harness(commands);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    let rect = h.state().panel.lane_rect(lane).expect("the person's lane is on screen");
    assert!(rect.width() > 0.0, "the lane has room: {rect:?}");
    h.snapshot_options("who_track", &sw_ui_testkit::snapshot_options());
}

/// The open-widget menu offers the timeline under the session's widgets.
#[test]
fn the_timeline_registers_itself_as_a_session_widget() {
    let info = inventory::iter::<ve_widget::WidgetInfo>().find(|info| info.base_title == "Timeline");
    let info = info.expect("the timeline is registered");
    assert_eq!(info.group_path, "session");
    assert_eq!((info.spawn_fn)().base_title(), "Timeline");
}

/// A close puts the tapes in a new store: the timeline draws that one, without the closed session's lanes.
#[test]
fn a_closed_session_leaves_the_timeline() {
    let commands = cycled();
    let lane = commands.who_lane(actor_id(PERSON)).expect("the person's act opened their lane");
    let served = commands.clone().served();
    let mut h = harness(commands);
    settle(&mut h);
    assert!(h.state().panel.lane_rect(lane).is_some(), "the person's lane is drawn");
    futures_lite::future::block_on(served.session().discard_and_close(&CallContext::local())).expect("closed");
    settle(&mut h);
    assert_eq!(h.state().panel.lane_rect(lane), None, "the lane went with its store");
}
