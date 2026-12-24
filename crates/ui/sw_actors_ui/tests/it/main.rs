//! The Agents panel, headless through `egui_kittest`, over the real command API behind its gate: an agent's call
//! that the policy holds shows as a card, and the person answers, grants, stops and edits the policy by clicking.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

mod answers;
mod follow;
mod policy;
mod stop;
mod waiting;
mod whole;
mod widget;

use egui::vec2;
use egui_kittest::Harness;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use sw_actors::{Actors, Connection, Joining, Settings, actor_id};
use sw_actors_ui::{AgentsPanel, Api};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::sw_api_types::{ActorId, ActorKind, ApprovalOwned, Face, GrantOwned, SessionTime};
use sw_commands::{Commands, Served};
use sw_fake_device::{FakePortwright, vbus_cycle_args, vbus_cycle_path};
use sw_session_host::{Clock, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::{CallContext, ConnectionId};
use ww_si::{Millis, Nanos};

/// A session clock that moves only when a test moves it; a held call never expires on it.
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

/// The connection of agent `claude-code#1`.
const AGENT: Connection = Connection(1);

/// An agent's call on its way, polled by the test.
type Call = Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send>>;

/// The person "roman" at the window, agent `claude-code#1` on [AGENT], a fake Portwright under role `pw0`.
struct Bench {
    clock: Arc<TestClock>,
    commands: Commands,
    served: Arc<Served>,
    device: Arc<FakePortwright>,
    index: u32,
}

impl Bench {
    fn new() -> Self {
        let bench = Self::alone();
        let joining = Joining {
            name: "claude-code",
            kind: ActorKind::Agent,
            face: Face::Mcp,
            client: Some("Claude Code"),
        };
        bench.commands.actors().join(AGENT, &joining, bench.commands.now()).expect("the agent joins");
        bench
    }

    /// The person alone: no agent joined.
    fn alone() -> Self {
        let clock = Arc::new(TestClock::default());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock.clone(), Arc::new(Threads), [7; 16]);
        let device = Arc::new(FakePortwright::new());
        let index = commands.mount("pw0", device.clone()).expect("pw0 is a role");
        let served = Arc::new(commands.clone().served());
        Self { clock, commands, served, device, index }
    }

    fn agent_id() -> ActorId {
        actor_id("claude-code#1")
    }

    /// The panel over the gated API, settled. Its calls run on a manual runtime, settled at the start of each frame.
    fn harness(&self) -> Harness<'static, AgentsPanel> {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let api: Api = sw_api::Caller::local(self.served.clone()).promises(runtime);
        let commands = self.commands.clone();
        let panel = AgentsPanel::new(api, Arc::new(move || commands.now()));
        let mut h = sw_ui_testkit::settled(vec2(760.0, 900.0), manual, AgentsPanel::ui, panel);
        ve_theme::setup(&h.ctx);
        h.run_steps(4);
        h
    }

    /// The agent's `devices.pw0.plug.vbus_cycle(500 ms)`, polled once so the policy holds it for an answer.
    fn agent_cycles(&self) -> Call {
        let served = self.served.clone();
        let index = self.index;
        let mut call: Call = Box::pin(async move {
            let cx = CallContext::local().with_connection(ConnectionId(AGENT.0));
            let slot = served.devices(&cx, index).await?;
            let args = vbus_cycle_args(Millis::new(500)).expect("the arguments serialize");
            slot.call(&cx, &vbus_cycle_path(), args).await
        });
        assert!(poll(&mut call).is_none(), "the policy holds an actuate call of an agent");
        call
    }

    fn approvals(&self) -> Vec<ApprovalOwned> {
        let all = ApprovalFilter { actor: None, pending: false };
        futures_lite::future::block_on(self.served.actors().approvals(&CallContext::local(), all))
            .expect("the person reads the approvals")
            .into_inner()
    }

    fn grants(&self) -> Vec<GrantOwned> {
        futures_lite::future::block_on(self.served.actors().grants(&CallContext::local()))
            .expect("the person reads the grants")
            .into_inner()
    }
}

/// Polls an agent's call once: its answer, or `None` while it waits.
fn poll(call: &mut Call) -> Option<Result<Vec<u8>, Error>> {
    futures_lite::future::block_on(futures_lite::future::poll_once(call))
}

/// Whether the control labelled `label` is disabled.
fn disabled(h: &Harness<'_, AgentsPanel>, label: &str) -> bool {
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    h.get_by_label(label).accesskit_node().is_disabled()
}
