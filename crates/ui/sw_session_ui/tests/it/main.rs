//! The Sources tool, headless through `egui_kittest`, over the real command API behind its gate with a fake
//! Portwright under `pw0`: the person ticks sources, records them and stops, as an agent would over MCP.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

mod record;
mod takes;

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{SessionTime, SourceRefOwned};
use sw_api::sw_capture_api::{Capture as _, CaptureState};
use sw_api::sw_session_api::{Session as _, SourceInfoOwned, Sources as _};
use sw_commands::{Clock, Commands, Served, Threads};
use sw_fake_device::FakePortwright;
use sw_session_ui::{Api, SourcesPanel};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_si::Nanos;

/// The size of the left panel the tab sits in.
const SIZE: [f32; 2] = [320.0, 420.0];
/// The longest a test waits for the tab to show what it asked for.
const WAIT_MAX: Duration = Duration::from_secs(5);
/// The pause between two frames of that wait.
const FRAME: Duration = Duration::from_millis(5);

/// A session clock that moves only when a test moves it.
#[derive(Default)]
struct TestClock {
    nanos: AtomicI64,
}

impl Clock for TestClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(self.nanos.load(Ordering::SeqCst)))
    }

    fn wall_zero(&self) -> sw_commands::Tick {
        sw_commands::Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(futures_lite::future::pending())
    }
}

/// The person "roman" at the window and a fake Portwright under role `pw0`.
struct Bench {
    clock: Arc<TestClock>,
    commands: Commands,
    served: Arc<Served>,
}

impl Bench {
    fn new() -> Self {
        let clock = Arc::new(TestClock::default());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock.clone(), Arc::new(Threads), [7; 16]);
        commands.mount("pw0", Arc::new(FakePortwright::new())).expect("pw0 is a role");
        let served = Arc::new(commands.clone().served());
        Self { clock, commands, served }
    }

    /// The tab over the gated API, once it shows the sources of pw0. Its calls run on a manual runtime, settled at
    /// the start of each frame: what a call answers by then shows in that frame.
    fn harness(&self) -> Harness<'static, SourcesPanel> {
        self.harness_of(SIZE)
    }

    /// [Self::harness] in a panel of `size`.
    fn harness_of(&self, size: [f32; 2]) -> Harness<'static, SourcesPanel> {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let api: Api = sw_api::Caller::local(self.served.clone()).promises(runtime);
        let commands = self.commands.clone();
        let panel = SourcesPanel::new(api, Arc::new(move || commands.now()));
        let mut h = sw_ui_testkit::settled(vec2(size[0], size[1]), manual, SourcesPanel::ui, panel);
        ve_theme::setup(&h.ctx);
        until(&mut h, "the sources of pw0", |h| h.query_by_label("pw0").is_some());
        h
    }

    fn sources(&self) -> Vec<SourceInfoOwned> {
        let sources = futures_lite::future::block_on(self.served.session().sources().list(&CallContext::local()));
        sources.expect("the person reads the sources").into_inner()
    }

    fn state(&self) -> CaptureState {
        futures_lite::future::block_on(self.served.capture().state(&CallContext::local())).expect("the state reads")
    }

    /// The sources the session records now, in the order they started.
    fn recorded(&self) -> Vec<SourceRefOwned> {
        let recorded = futures_lite::future::block_on(self.served.capture().recorded(&CallContext::local()));
        recorded.expect("the sources recorded read").into_inner()
    }
}

/// Runs frames until `done` holds; `what` names it when it does not within [WAIT_MAX]. The answers come from the
/// runtime's threads, so it waits by time and lets them run between the frames.
fn until(h: &mut Harness<'_, SourcesPanel>, what: &str, done: impl Fn(&Harness<'_, SourcesPanel>) -> bool) {
    let end = Instant::now() + WAIT_MAX;
    loop {
        h.step();
        if done(h) {
            h.run_steps(2);
            return;
        }
        assert!(Instant::now() < end, "the tab never showed {what}");
        std::thread::sleep(FRAME);
    }
}

/// Whether the control labelled `label` is disabled.
fn disabled(h: &Harness<'_, SourcesPanel>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}
