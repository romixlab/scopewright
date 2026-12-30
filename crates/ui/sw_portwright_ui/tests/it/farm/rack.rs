//! A rack of mock dongles on a hub in memory, and the farm opened on them.

use egui::accesskit::Role;
use egui::{Id, Pos2, ScrollArea, Theme, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use portwright_api::{Ampere, MeterReading, VbusState, Volt};
use std::future::poll_fn;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use sw_actors::{Actors, Settings};
use sw_api::sw_api_types::{RoleOwned, SessionTime};
use sw_commands::{Commands, Tick};
use sw_devices::FakeHub;
use sw_mock_portwright::MockPortwright;
use sw_mock_portwright::mock::MockState;
use sw_panel_testkit::{shows, texts, until};
use sw_portwright_ui::farm::FarmWidget;
use sw_session_host::{Clock, Threads};
use sw_ui_testkit::Calls;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_widget::Widget;
use ve_widget::context::Context;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos, Second};
use ww_uart::RxChunkOwned;

/// The window's time of a frame. Not longer than the pause between two frames of a wait, so that no deadline of the
/// farm passes before the mocks had that long to answer.
const FRAME: Millis<u32> = Millis::new(4);

/// The size of the window of most tests: every tile of the rack is in view.
pub const WINDOW: Vec2 = Vec2::new(1_310.0, 640.0);

/// How far the clocks move on in each frame of [Rack::until].
const STEP: Millis<u32> = Millis::new(20);

/// How far the clocks move on between two frames of [Rack::walk].
const STRIDE: Millis<u32> = Millis::new(500);

/// The session's clock, which only the test moves. A clone is the same clock.
#[derive(Clone, Default)]
struct HandClock(Arc<Hand>);

#[derive(Default)]
struct Hand {
    now: AtomicI64,
    sleepers: Mutex<Vec<Waker>>,
}

impl HandClock {
    /// Moves it on by `by`.
    fn advance(&self, by: Millis<u32>) {
        self.0.now.fetch_add(i64::from(by.get()) * 1_000_000, Ordering::SeqCst);
        let sleepers = std::mem::take(&mut *self.0.sleepers.lock().expect("not poisoned"));
        sleepers.into_iter().for_each(Waker::wake);
    }
}

impl Clock for HandClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(self.0.now.load(Ordering::SeqCst)))
    }

    fn wall_zero(&self) -> Tick {
        Tick(0)
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        let clock = self.clone();
        Box::pin(poll_fn(move |cx| {
            // held while the time is read: an advance after it finds the waker
            let mut sleepers = clock.0.sleepers.lock().expect("not poisoned");
            if clock.now() >= at {
                return Poll::Ready(());
            }
            sleepers.push(cx.waker().clone());
            Poll::Pending
        }))
    }
}

/// A session with dongles on a hub, each under the role of its number: `pw0`, `pw1`.
pub struct Rack {
    pub commands: Commands,
    pub hub: Arc<FakeHub>,
    pub mocks: Vec<MockPortwright>,
    clock: HandClock,
}

/// The farm as the app holds it.
pub struct Opened {
    pub widget: FarmWidget,
    cx: Context,
}

pub type Window = Harness<'static, Opened>;

/// What a check looks at.
pub type View<'a> = Harness<'a, Opened>;

impl Rack {
    /// A session with `count` connected dongles, each with its plug on.
    pub fn of(count: usize) -> Self {
        let rack = Self::empty();
        (0..count).fold(rack, |mut rack, _| {
            rack.add(on(Ampere::milli(100)));
            rack
        })
    }

    /// A session whose hub finds nothing.
    pub fn empty() -> Self {
        let clock = HandClock::default();
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), Arc::new(clock.clone()), Arc::new(Threads), [1; 16]);
        commands.set_widget_kinds(["uart-terminal".to_owned(), "portwright-power".to_owned()]);
        let hub = Arc::new(FakeHub::new());
        commands.use_hub(hub.clone());
        Self { commands, hub, mocks: Vec::new(), clock }
    }

    /// Plugs in a dongle in `state` and connects it.
    pub fn add(&mut self, state: MockState) {
        let index = self.mocks.len();
        self.mocks.push(MockPortwright::start_with(state));
        self.plug(index);
    }

    /// Plugs the dongle of `index` in and connects it under its role.
    pub fn plug(&self, index: usize) {
        let key = self.hub.plug("portwright", &serial(index), self.mocks[index].api());
        self.name(&key, &role(index));
    }

    /// Gives the device of `key` the `role` and connects it.
    pub fn name(&self, key: &str, role: &str) {
        let api = self.commands.caller();
        let role = RoleOwned(MaxLen::new(role.to_owned()).expect("a short role"));
        let cx = CallContext::local();
        futures_lite::future::block_on(async {
            let devices = api.hub().devices(&cx).await.expect("the hub lists its devices").into_inner();
            let device = devices.into_iter().find(|device| device.key.0.as_str() == key).expect("it is plugged in");
            api.hub().bind(&cx, role.clone(), device.key).await.expect("the role is free");
            api.hub().connect(&cx, role).await.expect("the hub has the device");
        });
    }

    /// Takes the dongle of `index` off USB.
    pub fn unplug(&self, index: usize) {
        self.hub.unplug(&key(index));
    }

    /// The plug of the dongle of `index` sends `line` on its UART. Said before the farm opens: only then is it the
    /// test, not the mock, whom the farm hears.
    pub fn say(&self, index: usize, line: &str) {
        let bytes = MaxLen::new(format!("{line}\r\n").into_bytes()).expect("a short line");
        self.mocks[index].feed("uart[0].rx", None, &RxChunkOwned { end: None, flags: None, bytes });
    }

    /// Whether the plug of the dongle of `index` is on.
    pub fn is_on(&self, index: usize) -> bool {
        self.mocks[index].with(|state| state.plug_vbus == VbusState::On)
    }

    /// How often the plug of the dongle of `index` was cycled.
    pub fn cycles(&self, index: usize) -> u32 {
        self.mocks[index].with(|state| state.vbus_cycles)
    }

    /// Moves the clocks of the session and of the dongles on by `by`.
    pub fn advance(&self, by: Millis<u32>) {
        self.clock.advance(by);
        for mock in &self.mocks {
            mock.advance(by);
        }
    }

    /// The clocks move on by `by` while the farm is drawn, as in a window in view: what the dongles send meanwhile is taken
    /// as it comes. All at once, a minute of it would come in one frame.
    pub fn walk(&self, h: &mut Window, by: Millis<u32>) {
        let mut left = by.get();
        while left > 0 {
            let stride = left.min(STRIDE.get());
            self.advance(Millis::new(stride));
            h.step();
            std::thread::sleep(FRAME.into());
            left -= stride;
        }
    }

    /// [until] with these clocks running: a dongle tells a change only as its own clock moves on.
    pub fn until(&self, h: &mut Window, what: &str, done: impl Fn(&View<'_>) -> bool) {
        until(h, what, |h| {
            self.advance(STEP);
            done(h)
        });
    }

    /// The farm in a window of `size`, dark.
    pub fn open(&self, size: Vec2) -> Window {
        self.open_as(size, Theme::Dark)
    }

    /// The farm in a window of `size` in `theme`.
    pub fn open_as(&self, size: Vec2, theme: Theme) -> Window {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let (builder, render_state) = eventfull_headless::gpu_harness();
        // made in the first frame: the widgets' context holds the egui context that draws them, as in the app
        let mut shared = Some((self.commands.clone(), runtime, render_state));
        let mut calls = Calls::new(manual);
        let frame = move |ui: &mut egui::Ui, opened: &mut Opened| {
            if let Some((commands, runtime, render_state)) = shared.take() {
                opened.cx = sw_panels::context(commands, runtime, (ui.ctx().clone(), Some(render_state)));
                opened.widget.init(&opened.cx);
            }
            calls.frame(ui.ctx());
            let ground = ui.visuals().panel_fill;
            ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, ground);
            // as the frame of a tile does it
            ScrollArea::vertical().show(ui, |ui| opened.widget.ui(ui, &opened.cx, Id::unique("farm")));
        };
        let step = Second::from(FRAME).to_f64() as f32;
        let opened = Opened { widget: FarmWidget::default(), cx: Context::new(Box::new(())) };
        builder
            .with_context_setup(ve_theme::setup)
            .with_size(size)
            .with_theme(theme)
            .with_step_dt(step)
            .build_ui_state(frame, opened)
    }

    /// [Self::open] once every dongle of the rack says that it is live.
    pub fn live(&self) -> Window {
        let mut h = self.open(WINDOW);
        let live = format!("{} live", self.mocks.len());
        until(&mut h, "every dongle", |h| shows(h, &live));
        h
    }
}

/// The role of the dongle of `index`.
pub fn role(index: usize) -> String {
    format!("pw{index}")
}

/// The serial number of the dongle of `index`.
pub fn serial(index: usize) -> String {
    format!("A{index:03}")
}

/// The hub's key of the dongle of `index`.
pub fn key(index: usize) -> String {
    format!("usb:1209:0001:{}", serial(index))
}

/// A dongle whose plug is on and whose device takes `current`, with a release as its firmware.
pub fn on(current: Ampere) -> MockState {
    MockState {
        plug_vbus: VbusState::On,
        plug_vbus_mode: portwright_api::VbusMode::ForceOn { max_voltage: Volt::milli(5_500) },
        reading: MeterReading { vbus_in: Volt::milli(5_000), current },
        firmware_name: "portwright".to_owned(),
        firmware_version: [0, 24, 0],
        firmware_release: true,
        ..MockState::default()
    }
}

/// Moves the window's clock on by `by` in one frame.
pub fn wait(h: &mut Window, by: Millis<u32>) {
    let now = h.ctx.input(|input| input.time);
    h.input_mut().time = Some(now + f64::from(by.get()) / 1_000.0);
    h.step();
}

/// A click on the one control `label`, taken by the farm when this returns.
pub fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.step();
}

/// A click on the tile of `name`, beside its controls.
pub fn pick(h: &mut Window, name: &str) {
    let at = top(h, name);
    h.hover_at(at);
    h.drag_at(at);
    h.drop_at(at);
    h.step();
}

/// A point of the tile of `name` where none of its controls is.
pub fn top(h: &View<'_>, name: &str) -> Pos2 {
    h.get_by_role_and_label(Role::CheckBox, name).rect().left_top() + vec2(40.0, 14.0)
}

/// Rests the pointer at `at` until a tooltip shows.
pub fn point(h: &mut Window, at: Pos2) {
    h.hover_at(at);
    h.step();
    wait(h, Millis::new(1_000));
    h.run_steps(2);
}

/// Whether the one control `label` takes no click.
pub fn is_off(h: &View<'_>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Whether there is a control or a text `label`.
pub fn has(h: &View<'_>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

/// What the tile of `name` says of how the dongle stands.
pub fn word(h: &View<'_>, name: &str) -> String {
    h.get_by_role_and_label(Role::CheckBox, name).accesskit_node().value().unwrap_or_default()
}

/// The lines of the window that name the dongle `role`, after its role and serial number: what became of it.
pub fn told(h: &View<'_>, index: usize) -> Vec<String> {
    let start = format!("{} {}", role(index), serial(index));
    let lines = texts(h).into_iter();
    let mut told: Vec<String> = lines.filter_map(|line| Some(line.strip_prefix(&start)?.trim_start().to_owned())).collect();
    // a label says its text, and the run of glyphs in it says it again
    told.dedup();
    told
}
