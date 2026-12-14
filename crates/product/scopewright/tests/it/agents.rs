//! The Agents tab (AI-3): an agent's call that waits counted on the rail, named in the bottom bar and listed in
//! the tab, then answered from the Agents panel the tab opens.

use egui_kittest::kittest::{NodeT as _, Queryable};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use sw_actors::{Connection, Joining};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{ActorKind, Face, SessionTime};
use sw_commands::Clock;
use sw_fake_device::{FakePortwright, vbus_cycle_args, vbus_cycle_path};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::{CallContext, ConnectionId};
use ww_si::{Millis, Nanos};

use scopewright::session::Session;

use crate::ui::{app, app_on};

/// A session clock that never moves: the time left on a card is the same in every run.
struct StillClock;

impl Clock for StillClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(0))
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(futures_lite::future::pending())
    }
}

/// An agent's call on its way, polled by the test.
type Call = Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send>>;

/// A session that agent `claude-code#1` joined, with a fake Portwright under role `pw0`, and the agent's
/// `devices.pw0.plug.vbus_cycle(500 ms)`, held by the policy for the person's answer.
fn agent_waits() -> (Session, Arc<FakePortwright>, Call) {
    let session = Session::on_clock("roman", [1; 16], Arc::new(StillClock));
    let commands = session.commands();
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    commands.actors().join(Connection(1), &joining, commands.now()).expect("the agent joins");
    let device = Arc::new(FakePortwright::new());
    let index = commands.mount("pw0", device.clone()).expect("pw0 is a role");
    let served = session.served().clone();
    let mut call: Call = Box::pin(async move {
        let cx = CallContext::local().with_connection(ConnectionId(1));
        let slot = served.devices(&cx, index).await?;
        let args = vbus_cycle_args(Millis::new(500)).expect("the arguments serialize");
        slot.call(&cx, &vbus_cycle_path(), args).await
    });
    assert!(poll(&mut call).is_none(), "the policy holds an actuate call of an agent");
    (session, device, call)
}

/// Polls an agent's call once: its answer, or `None` while it waits.
fn poll(call: &mut Call) -> Option<Result<Vec<u8>, Error>> {
    futures_lite::future::block_on(futures_lite::future::poll_once(call))
}

/// Opens the Agents tab of the left panel.
fn agents_tab(h: &mut egui_kittest::Harness<'static, scopewright::App>) {
    h.get_by_label(sw_actors_ui::AGENTS_TITLE).click();
    h.run_steps(4);
}

#[test]
fn the_agents_tab_opens_the_agents_panel() {
    let mut h = app();
    agents_tab(&mut h);
    h.get_by_label("No call waits for your answer.");
    h.get_by_label("Open the Agents panel").click();
    h.run_steps(4);
    h.get_by_label("Stop every agent");
    h.get_by_label("roman");
    h.get_by_label("Waiting for you (0)");
    assert!(h.get_by_label("Open the Agents panel").accesskit_node().is_disabled(), "it is open on this page");
}

#[test]
fn a_call_that_waits_is_named_in_the_bottom_bar_and_answered_from_the_panel() {
    let (session, device, mut call) = agent_waits();
    let mut h = app_on(session);
    let notice = "claude-code#1 waits for your answer: devices.pw0.plug.vbus_cycle";
    assert!(h.query_by_label_contains(notice).is_some(), "the bottom bar names the call");

    agents_tab(&mut h);
    h.get_by_label("1 call waits for your answer:");
    h.get_by_label("claude-code#1: devices.pw0.plug.vbus_cycle");
    h.get_by_label("Open the Agents panel").click();
    h.run_steps(4);
    h.get_by_label("Waiting for you (1)");
    h.snapshot_options("agents_tab", &sw_ui_testkit::snapshot_options());
    h.get_by_label("Approve once").click();
    h.run_steps(4);
    assert!(poll(&mut call).expect("the call ends once approved").is_ok(), "the cycle runs");
    assert_eq!(device.cycles().len(), 1, "the device cycled once");
    h.get_by_label("Waiting for you (0)");
    h.get_by_label("No call waits for your answer.");
}
