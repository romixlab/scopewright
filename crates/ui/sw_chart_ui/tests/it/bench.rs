//! A session with a made bus, and a window with a chart tile.

use egui::{Pos2, vec2};
use egui_kittest::Harness;
use eventfull_view::Shared;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};
use sw_api_types::{RunId, SessionTime, TrackId, TrackRef};
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::{Capture, EventsTrack, Tick, TrackHints};
use sw_chart_ui::ChartWidget;
use sw_commands::{Commands, SettledTasks};
use sw_items::i2c::{I2C_CALL_PATH, I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use sw_session_host::Clock;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_widget::Widget;
use ve_widget::context::Context;
use ww_api::prelude::{MaxLen, U7, U11};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};
use ww_i2c::I2cAddress;
use ww_si::Nanos;
use ww_snapshots::Resolver;

/// The size of the window.
pub(crate) const SIZE: egui::Vec2 = vec2(760.0, 520.0);
/// Frames a computation takes at most, against a hang only.
const FRAMES_MAX: usize = 64;

static SNAPSHOTS: LazyLock<Resolver> = LazyLock::new(|| Resolver::offline(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")));

/// A clock that stands at the session's zero.
struct Held;

impl Clock for Held {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(0))
    }

    fn wall_zero(&self) -> Tick {
        Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(core::future::ready(()))
    }
}

/// A session with one recording that still runs.
pub(crate) struct Bench {
    pub(crate) commands: Commands,
    tasks: Arc<SettledTasks>,
    capture: Capture,
    writer: EventsWriter,
    track: TrackId,
}

/// The window of a tile.
pub(crate) struct Window {
    pub(crate) tile: ChartWidget,
    cx: Option<Context>,
}

impl Bench {
    /// A session that records a track of `shape`.
    pub(crate) fn new(shape: &EventsTrack<'_>) -> Self {
        let clock = Arc::new(Held);
        let actors = sw_actors::Actors::new("Ann", sw_actors::Settings::default(), clock.now()).expect("one joins");
        let tasks = Arc::new(SettledTasks::new());
        let commands = Commands::new(Arc::new(actors), clock, tasks.clone(), [7; 16]);
        commands.set_snapshots(&SNAPSHOTS);
        let mut capture = commands.captures().begin(1).expect("a run");
        let (track, writer) = capture.add_events(shape, TrackHints::default()).expect("a track");
        Self { commands, tasks, capture, writer, track }
    }

    /// A session with an I2C bus: a host that asks two chips, one of which fails twice.
    pub(crate) fn i2c() -> Self {
        let mut bench = Self::new(&EventsTrack {
            label: "I2C",
            dimensions: &[],
            item_crate: sw_items::ITEMS_VERSION,
            item_path: I2C_CALL_PATH,
            item_wire: sw_items::WIRE,
            spans: true,
        });
        bench.push((0..12).map(|n| call(n, n % 5 == 3)));
        bench
    }

    /// A session with a CAN bus of three identifiers.
    pub(crate) fn can() -> Self {
        let mut bench = Self::new(&sw_can::frame_track(&[]));
        bench.push((0..900).map(|n| frame([n * 1_000, n * 1_000 + 100 + (n % 3) * 150 + n / 4], 0x100 + (n % 3) as u16 * 0x20)));
        bench
    }

    /// Adds items as `[start, end]` in microseconds and bytes, and seals them.
    pub(crate) fn push(&mut self, items: impl IntoIterator<Item = ([i64; 2], Vec<u8>)>) {
        for ([start, end], payload) in items {
            self.writer.push(Tick(start * 1_000), Tick(end * 1_000), 0, &payload).expect("the item is written");
        }
        self.writer.seal().expect("what was written is final");
    }

    pub(crate) fn track(&self) -> TrackRef {
        TrackRef { run: self.run(), track: self.track }
    }

    fn run(&self) -> RunId {
        self.capture.id()
    }

    /// A window with `tile`, once its chart is there.
    pub(crate) fn window(&self, tile: ChartWidget) -> Harness<'static, Window> {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let mut shared = Some((self.commands.clone(), runtime));
        let draw = move |window: &mut Window, ui: &mut egui::Ui| {
            ve_theme::setup(ui.ctx());
            let cx = window.cx.get_or_insert_with(|| {
                let (commands, runtime) = shared.take().expect("made once");
                let cx = sw_panels::context(commands, runtime, (ui.ctx().clone(), None));
                window.tile.init(&cx);
                cx
            });
            window.tile.logic(cx);
            window.tile.ui(ui, cx, egui::Id::new("tile"));
        };
        let mut h = sw_ui_testkit::settled_with(SIZE, (manual, Arc::clone(&self.tasks)), draw, Window { tile, cx: None });
        settle(&mut h);
        h
    }

    /// What the views of the window share.
    pub(crate) fn shared(&self, h: &Harness<'_, Window>) -> Shared {
        self.context(h).get().1
    }

    pub(crate) fn context(&self, h: &Harness<'_, Window>) -> eventfull_view::ViewContext {
        sw_timeline_ui::view_context(&h.ctx, self.commands.captures().clock().key())
    }
}

/// Steps until the chart is computed.
pub(crate) fn settle(h: &mut Harness<'_, Window>) {
    h.run_steps(2);
    for _ in 0..FRAMES_MAX {
        if !h.state().tile.is_computing() {
            h.run_steps(2);
            return;
        }
        h.step();
    }
    panic!("the chart was not computed: {:?}", h.state().tile.error());
}

/// Moves the pointer to `at` and lets it rest there.
pub(crate) fn point(h: &mut Harness<'_, Window>, at: Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(2);
}

/// Clicks where the pointer is, at `at`.
pub(crate) fn click(h: &mut Harness<'_, Window>, at: Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
}

/// The `n`-th transaction of the made bus.
pub(crate) fn call(n: i64, is_failed: bool) -> ([i64; 2], Vec<u8>) {
    let at = [n * 1_000, n * 1_000 + 300];
    let data = MaxLen::new(vec![n as u8, 0x10]).expect("short enough");
    let error = || MaxLen::new("no acknowledge".to_owned()).expect("short enough");
    let call = I2cCallOwned {
        start: Nanos::new(at[0] * 1_000),
        end: Nanos::new(at[1] * 1_000),
        addr: I2cAddress::Seven(U7::new(if n % 2 == 0 { 0x68 } else { 0x08 }).expect("7 bits")),
        parts: MaxLen::new(vec![I2cPartOwned::Write { data }]).expect("one part"),
        outcome: if is_failed {
            I2cOutcomeOwned::Failed { error: error() }
        } else {
            I2cOutcomeOwned::Done
        },
    };
    (at, call.to_ww_bytes_owned().expect("the call encodes"))
}

fn frame(at: [i64; 2], id: u16) -> ([i64; 2], Vec<u8>) {
    let id = CanId::Standard(U11::new(id).expect("11 bits"));
    let frame = FrameOwned {
        id,
        kind: FrameKind::Data,
        data: MaxLen::new(vec![0xAB]).expect("one byte"),
    };
    (at, RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect("the frame encodes"))
}
