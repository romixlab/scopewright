//! An agent captures nothing without the person: whatever else it may do, each start is asked.

use crate::made::{App, spec, until};
use futures_lite::future::block_on;
use sw_actors::{Connection, Joining};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::sw_api_types::{ActorKind, AnswerOwned, ApprovalOwned, Face};
use sw_api::sw_traffic_api::Traffic as _;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;

/// The connection of the agent.
const AGENT: Connection = Connection(1);

#[test]
fn each_capture_of_an_agent_is_asked() {
    let app = App::new();
    let commands = &app.bench.commands;
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    commands.actors().join(AGENT, &joining, commands.clock().now()).expect("the agent joins");
    let served = commands.clone().served();
    let person = CallContext::local();
    let pending = || -> Vec<ApprovalOwned> {
        let filter = ApprovalFilter { actor: None, pending: true };
        block_on(served.actors().approvals(&person, filter)).expect("readable").into_inner()
    };
    for answer in [
        AnswerOwned::Once,
        AnswerOwned::Refuse { why: MaxLen::new("no".to_owned()).expect("short") },
    ] {
        let is_yes = answer == AnswerOwned::Once;
        let called = commands.clone().served();
        let call = std::thread::spawn(move || {
            let agent = CallContext::local().with_connection(ConnectionId(AGENT.0));
            block_on(called.traffic().record(&agent, spec(&["eth0"])))
        });
        until("the person is asked", || !pending().is_empty());
        let asked = pending().remove(0);
        assert_eq!(asked.path.as_str(), "traffic.record");
        assert!(app.pc.asked().len() <= usize::from(!is_yes), "nothing opens before the answer");
        let always = block_on(served.actors().answer(&person, asked.id, AnswerOwned::Always));
        assert!(always.is_err(), "no yes covers the next capture");
        block_on(served.actors().answer(&person, asked.id, answer)).expect("answered");
        let reply = call.join().expect("the call ends");
        assert_eq!(reply.is_ok(), is_yes, "{reply:?}");
        if is_yes {
            until("the helper was started", || app.pc.asked().len() == 1);
            block_on(sw_api::sw_capture_api::Capture::stop(&served.capture(), &person, None)).expect("it stops");
            until("it is over", || app.sources().running.is_none());
        }
    }
    assert_eq!(app.pc.asked().len(), 1, "the one that the person allowed");
}
