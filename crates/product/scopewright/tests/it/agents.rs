//! The Edit menu (PLAT-72) and its Agents window (AI-3): an agent's call that waits, counted and named in the bottom
//! bar, and answered in the window.

use egui_kittest::kittest::Queryable;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use sw_actors::{Actors, Connection, Joining};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{ActorKind, AnswerOwned, ApprovalId, Face, SessionTime};
use sw_fake_device::{FakePortwright, vbus_cycle_args, vbus_cycle_path};
use sw_session_host::Clock;
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

use crate::settled::TestSession;
use crate::ui::{app, app_on};

/// A session clock that never moves: the time left on a card is the same in every run.
pub(crate) struct StillClock;

impl Clock for StillClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(0))
    }

    fn wall_zero(&self) -> sw_commands::Tick {
        sw_commands::Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(futures_lite::future::pending())
    }
}

/// The app under test.
type Window = egui_kittest::Harness<'static, crate::ui::Settled>;

/// An agent's call on its way, polled by the test.
type Call = Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send>>;

/// A session that agent `claude-code#1` joined, with a fake Portwright under role `pw0`, and the agent's
/// `devices.pw0.plug.vbus_cycle(500 ms)`, held by the policy for the person's answer.
fn agent_waits() -> (TestSession, Arc<FakePortwright>, Call) {
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(StillClock));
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
    let call = cycles(&session, index);
    (session, device, call)
}

/// The agent's `vbus_cycle(500 ms)` on the device at `index` of `session`, held for the person's answer.
fn cycles(session: &TestSession, index: u32) -> Call {
    let served = session.served().clone();
    let mut call: Call = Box::pin(async move {
        let cx = CallContext::local().with_connection(ConnectionId(1));
        let slot = served.devices(&cx, index).await?;
        let args = vbus_cycle_args(Millis::new(500)).expect("the arguments serialize");
        slot.call(&cx, &vbus_cycle_path(), args).await
    });
    assert!(poll(&mut call).is_none(), "the policy holds an actuate call of an agent");
    call
}

/// Polls an agent's call once: its answer, or `None` while it waits.
fn poll(call: &mut Call) -> Option<Result<Vec<u8>, Error>> {
    futures_lite::future::block_on(futures_lite::future::poll_once(call))
}

/// Picks `entry` in the Edit menu.
fn edit(h: &mut Window, entry: &str) {
    h.get_by_label("Edit").click();
    h.run_steps(2);
    crate::ui::rail_button(h, entry).click();
    h.run_steps(6);
}

/// Edit, Agents opens the Agents window and closes it again; the left panel's rail has no Agents button.
#[test]
fn edit_agents_opens_and_closes_the_agents_window() {
    let mut h = app();
    assert!(h.query_by_label(sw_actors_ui::AGENTS_TITLE).is_none(), "no Agents button on the rail");
    edit(&mut h, sw_actors_ui::AGENTS_TITLE);
    h.get_by_label("Stop every agent");
    h.get_by_label("roman");
    h.get_by_label("Waiting for you (0)");
    assert!(
        !h.state().app().shell().page_widgets(h.state().app().shell().page()).any(sw_actors_ui::is_agents),
        "no centre tab"
    );
    edit(&mut h, sw_actors_ui::AGENTS_TITLE);
    assert!(h.query_by_label("Stop every agent").is_none(), "a second pick closes the window");
}

/// Edit, Settings opens the window File, Settings opens.
#[test]
fn edit_settings_opens_the_settings_window() {
    let mut h = app();
    assert!(!h.state().app().shell().chrome().settings_open(), "closed at the start");
    edit(&mut h, "Settings…");
    assert!(h.state().app().shell().chrome().settings_open(), "open after the pick");
}

/// The Agents window is as large as its content: the policy's last column and last button show unscrolled. In a small
/// OS window it stays inside.
#[test]
fn the_agents_window_fits_its_content_within_the_screen() {
    let mut h = app();
    h.set_size(egui::vec2(1400.0, 1200.0));
    edit(&mut h, sw_actors_ui::AGENTS_TITLE);
    let window = agents_rect(&h);
    for label in ["Order", "Save policy"] {
        assert!(window.contains_rect(h.get_by_label(label).rect()), "{label} shows in {window}");
    }
    assert!(
        window.right() - h.get_by_label("Order").rect().right() < 100.0,
        "no empty room beside the rules: {window}"
    );
    assert!(window.bottom() - h.get_by_label("Save policy").rect().bottom() < 100.0, "nor below: {window}");

    h.set_size(egui::vec2(500.0, 400.0));
    h.run_steps(6);
    let (screen, window) = (h.ctx.content_rect(), agents_rect(&h));
    assert!(screen.contains_rect(window), "{window} inside {screen}");
}

/// Where the Agents window lies.
fn agents_rect(h: &Window) -> egui::Rect {
    let id = egui::Id::unique("sw.agents_window");
    h.ctx.memory(|m| m.area_rect(id)).expect("the Agents window is open")
}

#[test]
fn a_call_that_waits_is_named_in_the_bottom_bar_and_answered_in_the_window() {
    let (session, device, mut call) = agent_waits();
    let mut h = app_on(session);
    let notice = "claude-code#1 waits for your answer: plug vbus cycle on pw0";
    h.get_by_label_contains(&format!("Messages: 0 errors, 1 warnings, {notice}"));

    h.get_by_label("1 call waits").click();
    h.run_steps(6);
    h.get_by_label("Waiting for you (1)");
    crate::picture::picture(&mut h, "agents_window");
    h.get_by_label("Approve once").click();
    h.run_steps(4);
    assert!(poll(&mut call).expect("the call ends once approved").is_ok(), "the cycle runs");
    assert_eq!(device.cycles().len(), 1, "the device cycled once");
    h.get_by_label("Waiting for you (0)");
    assert!(h.query_by_label("1 call waits").is_none(), "the entry goes with the last call");
    h.get_by_label_contains("Messages: 0 errors, 0 warnings, claude-code#1: plug vbus cycle on pw0, approved");
}

/// The message of a waiting call, seen in the list, warns until the call is over, however it ends; then it says how,
/// without its action.
#[test]
fn a_waiting_calls_message_ends_with_the_call() {
    let ends: [(&str, fn(&Actors, ApprovalId)); 3] = [
        ("refused", |actors, call| {
            let no = AnswerOwned::Refuse { why: MaxLen::new("no".to_owned()).expect("short") };
            actors.answer(Connection::LOCAL, call, no, StillClock.now()).expect("the person refuses");
        }),
        ("expired without an answer", Actors::expire),
        ("withdrawn, as its caller left", |actors, _| actors.leave(Connection(1))),
    ];
    for (said, end) in ends {
        let (session, _device, _call) = agent_waits();
        let actors = session.commands().actors().clone();
        let mut h = app_on(session);
        h.get_by_label_contains("Messages: 0 errors, 1 warnings").click();
        h.run_steps(6);
        h.get_by_label("Answer");
        h.get_by_label_contains("Messages: 0 errors, 1 warnings");

        end(&actors, waiting_call(&actors));
        h.run_steps(6);
        h.get_by_label_contains("Messages: 0 errors, 0 warnings");
        h.get_by_label(&format!("claude-code#1: plug vbus cycle on pw0, {said}"));
        assert!(h.query_by_label("Answer").is_none(), "nothing is left to answer");
    }
}

/// The line of a call that is over stays in the bar until the person clears it from the list.
#[test]
fn the_line_of_an_ended_call_is_cleared_from_the_bar() {
    let (session, _device, _call) = agent_waits();
    let actors = session.commands().actors().clone();
    let mut h = app_on(session);
    actors.expire(waiting_call(&actors));
    h.run_steps(6);
    let ended = "claude-code#1: plug vbus cycle on pw0, expired";
    h.get_by_label_contains("Messages: 0 errors, 0 warnings").click();
    h.run_steps(6);
    assert!(h.query_all_by_label_contains(ended).next().is_some(), "the bar and the list say how it ended");
    h.get_by_label("Clear").click();
    h.run_steps(6);
    assert!(h.query_all_by_label_contains(ended).next().is_none(), "the line is gone from the bar and the list");
}

/// The bar's entry keeps its place for a moment when the last call ends: a click on its way there opens no other window.
#[test]
fn a_late_click_on_the_calls_that_wait_opens_the_agents_window() {
    let (session, _device, _call) = agent_waits();
    let actors = session.commands().actors().clone();
    let mut h = app_on(session);
    let place = h.get_by_label("1 call waits").rect().center();
    actors.expire(waiting_call(&actors));
    h.run_steps(2);
    assert!(h.query_by_label("1 call waits").is_none(), "no call waits");
    h.hover_at(place);
    h.drag_at(place);
    h.drop_at(place);
    h.run_steps(6);
    assert!(!h.state().app().shell().chrome().settings_open(), "the click opened no settings");
    h.get_by_label("Waiting for you (0)");

    // ten seconds of a harness that draws four frames a second, and a few more
    h.run_steps(48);
    assert!(h.query_by_label("0 calls wait").is_none(), "then the entry goes");
}

/// The call that waits.
fn waiting_call(actors: &Actors) -> ApprovalId {
    let pending = actors.approvals(ApprovalFilter { actor: None, pending: true }, StillClock.now());
    pending.first().expect("one call waits").id
}

/// A message's Answer opens the Agents window with its call in view, also when the call lies below the window's edge.
#[test]
fn answer_opens_the_agents_window_at_the_call() {
    let (session, _device, _call) = agent_waits();
    let index = session.commands().mount("pw1", Arc::new(FakePortwright::new())).expect("pw1 is a role");
    let _newer = cycles(&session, index);
    let mut h = app_on(session);
    h.set_size(egui::vec2(900.0, 330.0));
    h.run_steps(6);
    h.get_by_label_contains("Messages: 0 errors, 2 warnings").click();
    h.run_steps(6);
    // the list has the newest first: the last Answer is the older call's, whose card lies below the newer one's
    h.get_all_by_label("Answer").last().expect("an action each").click();
    h.run_steps(20);
    let window = agents_rect(&h);
    let device = h.get_by_label("on pw0").rect();
    assert!(window.contains_rect(device), "the card of pw0's call at {device} shows in {window}");
    let newer = h.get_by_label("on pw1").rect();
    let fixed = h.get_by_label("Stop every agent").rect();
    assert!(newer.bottom() < fixed.bottom(), "the newer call at {newer} scrolled away under {fixed}");
}
