//! The timeline panel in a headless egui with wgpu: the person's power cycle of pw0 through the session's commands
//! draws as a span on the person's lane of the Who track, and an I2C transaction on its bus's lane. A sound file draws
//! as a waveform and plays on a fake sound device. The commentary lane shows the threads and posts as the person.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

mod any_series;
mod ask;
mod asked;
mod burst_groups;
mod bursts;
mod comments;
mod cursor;
mod demo;
mod export;
mod field_drag;
mod filter_track;
mod folds;
mod graphs;
mod heat_map;
mod histogram_chart;
mod i2c;
mod idle;
mod keep_rules;
mod lane_export;
mod lane_filters;
mod lane_heads;
mod lane_order;
mod lanes_arranged;
mod lead;
mod levels;
mod linked;
mod live;
mod live_light;
mod logic_rows;
mod looks;
mod marks;
mod marks_by_hand;
mod module_entries;
mod not_recording;
mod operators;
mod orientation;
mod own_types;
mod packets;
mod past_lane;
mod pictures;
mod play_live;
mod popped_out;
mod puck;
mod rate;
mod recompute;
mod record;
mod removed;
mod respan;
mod runs;
mod selected;
mod session;
mod shown;
mod sound;
mod sound_card;
mod sounds;
mod span;
mod spectrogram;
mod spectrum;
mod spectrum_chart;
mod spectrum_export;
mod split;
mod spotlight;
mod start_script;
mod to_table;
mod transport;
mod two_timelines;
mod uart;
mod views;
mod warning;
mod wave_items;
mod window_tools;
mod xy;
mod xy_long;

use egui::vec2;
use egui_kittest::Harness;
use session::TestSession;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use sw_actors::{Actors, Settings, actor_id};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_api_types::SessionTime;
use sw_commands::SettledTasks;
use sw_fake_device::{FakePortwright, vbus_cycle_args, vbus_cycle_path};
use sw_session_host::Clock;
use sw_spectrum_ui::SpectrumWidget;
use sw_timeline_ui::{DemoXyWidget, EventTableWidget, HistogramWidget, TimelinePanel, XyWidget};
use ve_basics::RepaintOwner;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_theme::transport::{KeyText, RecordKey, RecordLight};
use ve_widget::Widget;
use ve_widget::context::Context;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_si::{Millis, Nanos};

/// The person at the app.
const PERSON: &str = "ada";
const SIZE: [f32; 2] = [900.0, 360.0];
/// The height of the app's bottom bar.
const BAR_PX: f32 = 24.0;
/// Session time when the person cycles pw0: 2 s in.
const CYCLE_AT_NS: i64 = 2_000_000_000;
/// How far the session clock moves at each reading: the cycle's span is two steps, from the gate's check to the
/// request sent to the device, and from there to its answer.
const STEP_NS: i64 = 750_000_000;
/// Where the session clock is held once the cycle is done.
const HELD_AT_NS: i64 = 5_000_000_000;

/// A session clock that, while [Self::drive] holds, moves [STEP_NS] at each reading from the thread that called it,
/// so the act it drives has a width; every other reader, such as a background job of the session's own `Threads`
/// (TL-236), only ever sees it as it is, never moving it itself. No real time decides what is drawn.
struct SteppingClock {
    now_ns: AtomicI64,
    step_ns: AtomicI64,
    /// The thread [Self::drive] last named, while [Self::step_ns] is not 0.
    driver: Mutex<Option<ThreadId>>,
    /// Where session time 0 stands in UTC, ns after the Unix epoch.
    wall_zero_ns: i64,
}

impl SteppingClock {
    /// Held at `at`, moving for no one yet, its time 0 at the Unix epoch.
    fn new(at: i64) -> Self {
        Self::on_wall(at, 0)
    }

    /// Held at `at`, moving for no one yet, its time 0 at `wall_zero_ns` after the Unix epoch.
    fn on_wall(at: i64, wall_zero_ns: i64) -> Self {
        Self {
            now_ns: AtomicI64::new(at),
            step_ns: AtomicI64::new(0),
            driver: Mutex::new(None),
            wall_zero_ns,
        }
    }

    /// From `at`, moves [step] at each reading from this thread until [Self::hold]: the act this thread drives has a
    /// width of its own steps, whatever else reads the clock meanwhile.
    fn drive(&self, at: i64, step: i64) {
        self.now_ns.store(at, Ordering::SeqCst);
        *self.driver.lock().expect("not poisoned") = Some(std::thread::current().id());
        self.step_ns.store(step, Ordering::SeqCst);
    }

    /// Holds at `at`: nobody moves it until the next [Self::drive].
    fn hold(&self, at: i64) {
        self.step_ns.store(0, Ordering::SeqCst);
        *self.driver.lock().expect("not poisoned") = None;
        self.now_ns.store(at, Ordering::SeqCst);
    }
}

impl Clock for SteppingClock {
    fn now(&self) -> SessionTime {
        let step = self.step_ns.load(Ordering::SeqCst);
        let driving = step != 0 && *self.driver.lock().expect("not poisoned") == Some(std::thread::current().id());
        let nanos = if driving {
            self.now_ns.fetch_add(step, Ordering::SeqCst)
        } else {
            self.now_ns.load(Ordering::SeqCst)
        };
        SessionTime::new(Nanos::new(nanos))
    }

    fn wall_zero(&self) -> sw_commands::Tick {
        sw_commands::Tick(self.wall_zero_ns)
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.now_ns.fetch_max(at.raw(), Ordering::SeqCst);
        Box::pin(core::future::ready(()))
    }
}

/// TL-236: hammering the clock from a thread other than the one driving it must never steal a step. Before the fix,
/// every reader advanced the clock, so a background reader during the act (a job of the session's own `Threads`)
/// made the driving thread's steps depend on scheduling, and the timeline drew the act one step late at random.
#[test]
fn the_driving_thread_steps_alone_however_hard_another_thread_reads() {
    let clock = Arc::new(SteppingClock::new(0));
    clock.drive(0, STEP_NS);
    let readers = std::thread::available_parallelism().map_or(4, std::num::NonZeroUsize::get).max(4);
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let background: Vec<_> = (0..readers)
        .map(|_| {
            let clock = clock.clone();
            let started = started.clone();
            let stop = stop.clone();
            std::thread::spawn(move || {
                started.fetch_add(1, Ordering::SeqCst);
                while !stop.load(Ordering::SeqCst) {
                    clock.now();
                }
            })
        })
        .collect();
    while started.load(Ordering::SeqCst) < readers {
        std::thread::yield_now();
    }
    let steps: Vec<i64> = (0..1_000)
        .map(|_| {
            std::thread::yield_now();
            clock.now().raw()
        })
        .collect();
    stop.store(true, Ordering::SeqCst);
    for reader in background {
        reader.join().expect("a background reader did not panic");
    }
    let expected: Vec<i64> = (0..1_000).map(|n| n * STEP_NS).collect();
    assert_eq!(steps, expected, "only the driving thread's reads moved the clock");
}

struct State {
    panel: TimelinePanel,
    cx: Context,
    /// The runtime of the panels' calls, settled at the start of each frame and after it.
    calls: sw_ui_testkit::Calls,
    /// The session's background work, waited for at the end of each frame.
    tasks: Arc<SettledTasks>,
    /// A widget beside the timeline, on the right half of the window.
    side: Option<Side>,
    /// The app's bottom bar with the transport of the window's timeline under the timeline, if the test shows one.
    bar: bool,
    /// The window's drawing tools in a bar of their own under it, if the test shows them.
    tools: bool,
    /// What of the page is drawn.
    page: Page,
    /// Lets a thread wake the window, as the shell of the app does.
    repaint: Option<RepaintOwner>,
    /// Whether egui draws each frame in two passes, as when a widget asks for another.
    twice: bool,
}

/// What of the timeline's page a frame draws.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    /// The timeline and the widget beside it.
    Whole,
    /// The widget alone, as in an OS window of its own.
    Side,
    /// Nothing, as another page shows: the timeline's logic runs.
    Away,
}

/// A widget beside the timeline: of a track or a pair, or a second timeline.
enum Side {
    Table(Box<EventTableWidget>),
    Histogram(Box<HistogramWidget>),
    Timeline(Box<TimelinePanel>),
    Xy(Box<XyWidget>),
    Spectrum(Box<SpectrumWidget>),
    DemoXy(Box<DemoXyWidget>),
}

impl Side {
    fn widget(&mut self) -> &mut dyn Widget {
        match self {
            Self::Table(table) => table.as_mut(),
            Self::Histogram(histogram) => histogram.as_mut(),
            Self::Timeline(timeline) => timeline.as_mut(),
            Self::Xy(xy) => xy.as_mut(),
            Self::Spectrum(spectrum) => spectrum.as_mut(),
            Self::DemoXy(xy) => xy.as_mut(),
        }
    }
}

/// The session with pw0 mounted, the person's cycle of it done, and the clock held after it.
fn cycled() -> TestSession {
    let clock = Arc::new(SteppingClock::new(0));
    let actors = Actors::new(PERSON, Settings::default(), clock.now()).expect("the person joins");
    let commands = TestSession::new(Arc::new(actors), clock.clone());
    let index = commands.mount("pw0", Arc::new(FakePortwright::new())).expect("pw0 is a role");
    let served = commands.clone().served();
    let cx = CallContext::local();
    clock.drive(CYCLE_AT_NS, STEP_NS);
    futures_lite::future::block_on(async {
        let slot = served.devices(&cx, index).await.expect("pw0 is there");
        let args = vbus_cycle_args(Millis::new(500)).expect("the arguments serialize");
        slot.call(&cx, &vbus_cycle_path(), args).await.expect("the cycle runs");
    });
    clock.hold(HELD_AT_NS);
    commands
}

fn harness(commands: TestSession) -> Harness<'static, State> {
    harness_of(commands, TimelinePanel::default())
}

/// The headless window with `panel` over the session of `commands`.
fn harness_of(commands: TestSession, panel: TimelinePanel) -> Harness<'static, State> {
    harness_stepped(commands, panel, (SIZE, 1.0 / 60.0))
}

/// The fonts that the app's theme brings and these windows lack, behind egui's own: the icons, and a raised minus.
fn fonts(ctx: &egui::Context) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    ve_theme::install_icon_font(ctx);
    let mono = egui::FontDefinitions::default().font_data.remove("Hack").expect("egui's own monospace font");
    let last = InsertFontFamily {
        family: egui::FontFamily::Proportional,
        priority: FontPriority::Lowest,
    };
    ctx.add_font(FontInsert::new("raised minus", egui::FontData::clone(&mono), vec![last]));
}

/// [harness_of] at `size`, each step `step` seconds of egui's time.
fn harness_stepped(commands: TestSession, panel: TimelinePanel, (size, step): ([f32; 2], f32)) -> Harness<'static, State> {
    let (builder, render_state) = eventfull_headless::gpu_harness();
    let (runtime, calls) = Runtime::manual(Wake::None, PromiseSettings::default());
    let tasks = Arc::clone(commands.tasks());
    let calls = sw_ui_testkit::Calls::new(calls);
    // made in the first frame: the widgets' context holds the egui context that draws them, as in the app
    let mut shared = Some((commands.into_commands(), runtime, render_state));
    builder
        .with_context_setup(fonts)
        .with_size(vec2(size[0], size[1]))
        .with_step_dt(step)
        .build_ui_state(
            move |ui, s: &mut State| {
                if let Some((commands, runtime, render_state)) = shared.take() {
                    s.cx = sw_panels::context(commands, runtime, (ui.ctx().clone(), Some(render_state)));
                    s.panel.init(&s.cx);
                    s.repaint = Some(RepaintOwner::new(ui.ctx()));
                }
                s.calls.settle();
                draw(ui, s);
                s.calls.settle_with(&s.tasks);
            },
            State {
                panel,
                cx: Context::new(Box::new(())),
                calls,
                tasks,
                side: None,
                bar: false,
                tools: false,
                page: Page::Whole,
                repaint: None,
                twice: false,
            },
        )
}

/// The bar's record key, at rest.
fn record_key() -> RecordKey {
    RecordKey {
        light: RecordLight::Idle,
        open: false,
        text: KeyText::new("Record"),
    }
}

/// Draws the timeline, and the widget beside it if there is one.
fn draw(ui: &mut egui::Ui, s: &mut State) {
    if s.twice && ui.ctx().current_pass_index() == 0 {
        ui.ctx().request_discard("the test draws each frame twice");
    }
    s.panel.logic(&s.cx);
    if s.bar {
        // as the app does: the timeline hides its own bar, so one transport shows
        drop(sw_timeline_ui::app_bar(ui.ctx()));
        let bar = sw_timeline_ui::transport(ui.ctx(), record_key());
        egui::Panel::bottom("bar").exact_size(BAR_PX).show(ui, |ui| ui.horizontal_centered(|ui| bar.ui(ui)));
    }
    if s.tools {
        let tools = sw_timeline_ui::window_tools(ui.ctx());
        egui::Panel::bottom("tools").exact_size(BAR_PX).show(ui, |ui| tools.ui(ui));
    }
    if s.page == Page::Away {
        return;
    }
    let Some(side) = &mut s.side else {
        // A pane of the app has all of its room, whatever the panel draws in it.
        ui.set_min_size(ui.available_size());
        s.panel.ui(ui, &s.cx, egui::Id::unique("timeline"));
        return;
    };
    let (left, right) = ui.available_rect_before_wrap().split_left_right_at_fraction(0.5);
    // Each half its own id, so two timelines' widgets do not share theirs.
    if s.page == Page::Whole {
        ui.scope_builder(egui::UiBuilder::new().id_salt("timeline").max_rect(left), |ui| {
            ui.set_min_size(ui.available_size());
            s.panel.ui(ui, &s.cx, egui::Id::unique("timeline"));
        });
    }
    ui.scope_builder(egui::UiBuilder::new().id_salt("side").max_rect(right), |ui| {
        let widget = side.widget();
        widget.logic(&s.cx);
        widget.ui(ui, &s.cx, egui::Id::unique("side"))
    });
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

/// The timeline meets its tile's edges: its frame pads it by nothing (TL-246).
#[test]
fn the_timeline_fills_its_tile_to_the_edges() {
    assert!(TimelinePanel::default().frame_spec().flush, "the frame pads the timeline by nothing");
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
    futures_lite::future::block_on(served.session().project().discard_and_close(&CallContext::local())).expect("closed");
    settle(&mut h);
    assert_eq!(h.state().panel.lane_rect(lane), None, "the lane went with its store");
}
