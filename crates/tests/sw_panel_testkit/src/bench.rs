//! A panel on the mock dongle, opened as the app opens it: by its kind, on a role, over the command API and its gate.

use egui::{Id, ScrollArea, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use egui_wgpu::RenderState;
use im_promise::{Runtime, Settings as PromiseSettings, Wake};
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned, WidgetSourceOwned};
use sw_commands::Commands;
use sw_mock_portwright::MockPortwright;
use sw_session_host::{Clock, SystemClock, Threads};
use sw_ui_testkit::GpuRest;
use ve_widget::Widget;
use ve_widget::context::Context;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// The role the mock dongle is mounted under.
pub const ROLE: &str = "portwright0";

/// Most frames [until] draws. A limit in time would fail a test on a busy PC, where a frame takes longer: the last of
/// twenty dongles needs 256 frames.
const FRAMES_MAX: Count<Item, u32> = Count::new(1_000);

/// How long [until] lets the mock's thread work between two frames.
const FRAME: Millis<u32> = Millis::new(5);

/// A session of the person with one mock dongle under [ROLE].
pub struct Bench {
    /// The session's commands.
    pub commands: Commands,
    /// The dongle: a test changes it and reads what the panel asked of it.
    pub mock: MockPortwright,
}

/// A panel as the app holds it.
pub struct Opened {
    widget: Box<dyn Widget>,
    cx: Context,
    gpu: GpuRest,
}

impl Opened {
    /// The person takes the panel to the window of `ctx`, as the app tells it; the harness still draws it.
    pub fn move_to(&mut self, ctx: &egui::Context) {
        self.widget.moved(ctx);
    }

    /// The GPU its window draws on. The window waits for it when it goes.
    #[must_use]
    pub const fn gpu(&self) -> &RenderState {
        self.gpu.state()
    }
}

impl Bench {
    /// A session with a dongle as it comes up.
    ///
    /// # Panics
    ///
    /// When the mock or the session does not start.
    #[must_use]
    pub fn start() -> Self {
        Self::on(MockPortwright::start())
    }

    /// A session with `mock` under [ROLE].
    ///
    /// # Panics
    ///
    /// When the session does not start.
    #[must_use]
    pub fn on(mock: MockPortwright) -> Self {
        Self::on_clock(mock, Arc::new(SystemClock::new()))
    }

    /// As [Self::start], the session's time told by `clock`.
    ///
    /// # Panics
    ///
    /// When the mock or the session does not start.
    #[must_use]
    pub fn start_on_clock(clock: Arc<dyn Clock>) -> Self {
        Self::on_clock(MockPortwright::start(), clock)
    }

    /// As [Self::on], the session's time told by `clock`.
    ///
    /// # Panics
    ///
    /// When the session does not start.
    #[must_use]
    pub fn on_clock(mock: MockPortwright, clock: Arc<dyn Clock>) -> Self {
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        commands.mount(ROLE, mock.api()).expect("the role is free");
        Self { commands, mock }
    }

    /// Takes the dongle off USB.
    pub fn unplug(&self) {
        self.commands.unmount(ROLE);
    }

    /// Puts the dongle back.
    ///
    /// # Panics
    ///
    /// When the session refuses the role.
    pub fn plug(&self) {
        self.commands.mount(ROLE, self.mock.api()).expect("the role is known");
    }

    /// The panel `kind` in a window of `size`, on `path` of the dongle's API: `gpio[0]`, `""` for the whole dongle.
    ///
    /// # Panics
    ///
    /// When no linked crate submits the kind.
    #[must_use]
    pub fn open(&self, kind: &str, path: &str, size: Vec2) -> Harness<'static, Opened> {
        let source = WidgetSourceOwned::Device(SourceRefOwned {
            role: RoleOwned(MaxLen::new(ROLE.to_owned()).expect("a short role")),
            path: MaxLen::new(path.to_owned()).expect("a short path"),
        });
        // spirit-level: allow(C0005) a test harness fails its test by panicking, and a kind nobody submits is a mistake of the test
        let known = sw_panels::widget_kind(kind).unwrap_or_else(|| panic!("no linked crate submits the kind {kind}"));
        self.show((known.spawn)(Some(&source)), size)
    }

    /// The panel `widget`, which belongs to no device, in a window of `size`. It scrolls where its tile would.
    /// It draws through wgpu, as the app does, so its small lanes have their GPU.
    #[must_use]
    pub fn show(&self, widget: Box<dyn Widget>, size: Vec2) -> Harness<'static, Opened> {
        let (builder, render_state) = eventfull_headless::gpu_harness();
        let gpu = GpuRest::of(render_state.clone());
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let mut calls = sw_ui_testkit::Calls::new(manual);
        // made in the first frame: the widgets' context holds the egui context that draws them, as in the app
        let mut shared = Some((self.commands.clone(), runtime, render_state));
        let draw = move |ui: &mut egui::Ui, opened: &mut Opened| {
            if let Some((commands, runtime, render_state)) = shared.take() {
                opened.cx = sw_panels::context(commands, runtime, (ui.ctx().clone(), Some(render_state)));
                opened.widget.init(&opened.cx);
            }
            calls.frame(ui.ctx());
            // as the frame of a tile does it, the work of a hidden tab first
            opened.widget.logic(&opened.cx);
            let scroll = opened.widget.frame_spec().scroll;
            ScrollArea::new(scroll).show(ui, |ui| opened.widget.ui(ui, &opened.cx, Id::unique("panel")));
        };
        let opened = Opened { widget, cx: Context::new(Box::new(())), gpu };
        builder.with_context_setup(ve_theme::setup).with_size(size).build_ui_state(draw, opened)
    }
}

/// Draws frames until `done` holds: the mock answers from a thread of its own. `what` names the wait in the panic.
///
/// # Panics
///
/// When `done` does not hold within 1000 frames.
pub fn until<S>(h: &mut Harness<'_, S>, what: &str, done: impl Fn(&Harness<'_, S>) -> bool) {
    until_some(h, what, |h| done(h).then_some(()));
}

/// Draws frames until `read` gives something, and returns it. `what` names the wait in the panic.
///
/// # Panics
///
/// When `read` gives nothing within 1000 frames.
pub fn until_some<S, T>(h: &mut Harness<'_, S>, what: &str, mut read: impl FnMut(&mut Harness<'_, S>) -> Option<T>) -> T {
    for _frame in 0..FRAMES_MAX.get() {
        h.step();
        if let Some(found) = read(h) {
            return found;
        }
        std::thread::sleep(FRAME.into());
    }
    // spirit-level: allow(C0005) a test harness fails its test by panicking
    panic!("waited for {what}; the window shows:\n{}", texts(h).join("\n"));
}

/// What the window says, one line per widget: its label, and its value where it has one: `current: 120 mA`.
pub fn texts<S>(h: &Harness<'_, S>) -> Vec<String> {
    let all = h.query_all(By::new().predicate(|_| true));
    let said = all.filter_map(|node| {
        let node = node.accesskit_node();
        match (node.label(), node.value()) {
            (Some(label), Some(value)) => Some(format!("{label}: {value}")),
            (label, value) => label.or(value),
        }
    });
    said.collect()
}

/// Whether a line of [texts] holds `text`.
pub fn shows<S>(h: &Harness<'_, S>, text: &str) -> bool {
    texts(h).iter().any(|line| line.contains(text))
}
