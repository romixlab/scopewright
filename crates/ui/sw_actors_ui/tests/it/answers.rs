//! A held call's card: Approve once, Grant for this session, Refuse with a reason.

use crate::{Bench, poll};
use egui_kittest::kittest::Queryable;
use sw_api::sw_api_types::ApprovalStateOwned;

#[test]
fn a_held_call_shows_a_card() {
    let bench = Bench::new();
    let _call = bench.agent_cycles();
    let mut h = bench.harness();
    h.run_steps(2);
    h.get_by_label("Waiting for you (1)");
    h.get_by_label("devices.pw0.plug.vbus_cycle");
    h.get_by_label("Approve once");
    assert_eq!(h.state().waiting(), 1);
    h.snapshot_options("agents_waiting", &sw_ui_testkit::snapshot_options());
}

#[test]
fn approve_once_runs_the_held_call() {
    let bench = Bench::new();
    let mut call = bench.agent_cycles();
    let mut h = bench.harness();
    h.get_by_label("Approve once").click();
    h.run_steps(4);
    let reply = poll(&mut call).expect("the call ends once approved");
    assert!(reply.is_ok(), "the cycle runs: {reply:?}");
    assert_eq!(bench.device.cycles().len(), 1, "the device cycled once");
    assert_eq!(h.state().waiting(), 0);
    h.get_by_label("Waiting for you (0)");
    h.get_by_label("1 answered calls");
    assert!(bench.grants().is_empty(), "approving once grants nothing");
}

#[test]
fn a_grant_for_the_session_shows_under_grants_until_revoked() {
    let bench = Bench::new();
    let mut call = bench.agent_cycles();
    let mut h = bench.harness();
    h.get_by_label("Grant pw0 actuate for this session").click();
    h.run_steps(4);
    assert!(poll(&mut call).expect("the call ends once granted").is_ok(), "the cycle runs");
    let grants = bench.grants();
    let [grant] = grants.as_slice() else {
        panic!("one grant: {grants:?}")
    };
    assert_eq!(grant.spec.actor, Bench::agent_id());
    h.get_by_label("Grants (1)");

    h.get_by_label("Revoke").click();
    h.run_steps(4);
    assert!(bench.grants().is_empty(), "the grant ends");
    h.get_by_label("Grants (0)");
}

#[test]
fn refuse_sends_the_reason_typed() {
    let bench = Bench::new();
    let mut call = bench.agent_cycles();
    let mut h = bench.harness();
    h.get_by_role(egui::accesskit::Role::TextInput).focus();
    h.run_steps(1);
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("not on the bench");
    h.run_steps(1);
    h.get_by_label("Refuse").click();
    h.run_steps(4);
    assert!(poll(&mut call).expect("the call ends once refused").is_err(), "the agent's call is refused");
    let approvals = bench.approvals();
    let [approval] = approvals.as_slice() else {
        panic!("one approval: {approvals:?}")
    };
    let ApprovalStateOwned::Refused { why, .. } = &approval.state else {
        panic!("refused: {approval:?}")
    };
    assert_eq!(why.as_str(), "not on the bench");
    assert_eq!(bench.device.cycles().len(), 0, "the device never cycled");
}

#[test]
fn hovering_an_actor_outlines_its_places_once_in_the_accent() {
    let bench = Bench::new();
    let _call = bench.agent_cycles();
    let mut h = bench.harness();
    h.run_steps(2);
    h.get_all_by_label("claude-code#1").next().expect("the agent's name on its card").hover();
    h.run_steps(2);
    h.snapshot_options("agents_actor_hovered", &sw_ui_testkit::snapshot_options());
}
