//! The switch with which the person follows an agent or a program (AI-5): in its row, off at first, theirs alone.

use crate::{AGENT, Bench, disabled};
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use sw_actors::{Connection, Joining};
use sw_actors_ui::AgentsPanel;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{ActorKind, CursorId, Face, SessionTime};
use sw_api::sw_view_api::{View as _, ViewError};
use wire_weaver::call::CallError;
use wire_weaver::{CallContext, ConnectionId};
use ww_si::Nanos;

const SWITCH: &str = "Follow claude-code#1";

/// The agent asks the view to put the playhead.
fn moves(bench: &Bench) -> Result<(), CallError<ViewError>> {
    let agent = CallContext::local().with_connection(ConnectionId(AGENT.0));
    let at = Some(SessionTime::new(Nanos::new(7)));
    block_on(bench.served.view().set_cursor(&agent, CursorId::Playhead, at))
}

fn is_on(h: &Harness<'_, AgentsPanel>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().toggled() == Some(Toggled::True)
}

fn click(h: &mut Harness<'_, AgentsPanel>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

/// Whom the person follows.
fn followed(bench: &Bench) -> Option<String> {
    bench.commands.following().map(|(_, name)| name)
}

#[test]
fn the_switch_lets_the_agent_move_the_playhead_until_it_is_off() {
    let bench = Bench::new();
    let mut h = bench.harness();
    assert!(!is_on(&h, SWITCH), "off at first");
    let refused = moves(&bench).expect_err("nobody is followed");
    assert!(matches!(refused, CallError::Api(ViewError::NotFollowed)), "{refused:?}");
    let told = refused.to_string();
    assert!(told.contains("Edit, Agents") && told.contains("Follow"), "it says where the switch is: {told}");

    click(&mut h, SWITCH);
    assert!(is_on(&h, SWITCH));
    moves(&bench).expect("the person follows it");

    click(&mut h, SWITCH);
    assert!(!is_on(&h, SWITCH));
    moves(&bench).expect_err("the person follows it no more");
}

#[test]
fn a_view_moved_by_hand_shows_the_switch_paused_and_goes_on_by_a_click() {
    let bench = Bench::new();
    let mut h = bench.harness();
    click(&mut h, SWITCH);
    assert!(h.query_by_label("Go on").is_none(), "nothing is paused");
    block_on(bench.served.view().pause_follow(&CallContext::local())).expect("the timeline tells of the hand");
    h.run_steps(4);
    h.get_by_label("paused");
    assert!(is_on(&h, SWITCH), "it is followed still");
    moves(&bench).expect_err("the person has the view");

    click(&mut h, "Go on");
    assert!(h.query_by_label("paused").is_none());
    moves(&bench).expect("it moves the view again");
}

/// One at a time, and none after its connection closed.
#[test]
fn following_another_ends_the_first_and_leaving_ends_it() {
    let bench = Bench::new();
    let joining = Joining {
        name: "bridge",
        kind: ActorKind::Tool,
        face: Face::Mcp,
        client: None,
    };
    let bridge = Connection(2);
    bench.commands.actors().join(bridge, &joining, bench.commands.now()).expect("the program joins");
    let mut h = bench.harness();
    click(&mut h, SWITCH);
    click(&mut h, "Follow bridge#1");
    assert!(!is_on(&h, SWITCH) && is_on(&h, "Follow bridge#1"), "one at a time");
    moves(&bench).expect_err("the first may no more");

    bench.commands.actors().leave(bridge);
    h.run_steps(4);
    assert_eq!(followed(&bench), None, "its connection closed");
}

#[test]
fn an_agent_does_not_switch_it_on() {
    let bench = Bench::new();
    let mut h = bench.harness();
    assert!(disabled(&h, "Follow roman"), "a person moves the view at any time");
    let agent = CallContext::local().with_connection(ConnectionId(AGENT.0));
    block_on(bench.served.view().follow(&agent, Bench::agent_id(), true)).expect_err("the person alone");
    h.run_steps(4);
    assert!(!is_on(&h, SWITCH));
    assert_eq!(followed(&bench), None);
}
