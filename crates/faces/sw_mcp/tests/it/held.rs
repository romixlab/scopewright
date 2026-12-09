//! A call the policy holds for the person: command-api.md section 7 and its variants, over MCP.

use crate::{Bench, cycle, params};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::Actors as _;
use sw_api_types::{AnswerOwned, ApprovalStateOwned};
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;

/// Steps 2 to 10: the agent executes, waits with progress naming the approval, the person approves, the device
/// cycles once on the person's authority.
#[tokio::test(start_paused = true)]
async fn an_approved_cycle_runs_after_progress_names_the_approval() {
    let mut bench = Bench::new().await;
    let peer = bench.client.peer().clone();
    let call = tokio::spawn(async move { peer.call_tool(params("execute", cycle())).await });
    let note = bench.notes.recv().await.expect("a progress notification");
    let pending = bench.pending().await;
    let [approval] = pending.as_slice() else {
        panic!("one approval: {pending:?}")
    };
    let expected = format!("waiting for approval #{} in the Agents panel", approval.id.0);
    assert_eq!(note.message.as_deref(), Some(expected.as_str()));
    assert_eq!(approval.path.as_str(), "devices.PW-1.plug.vbus_cycle");
    assert!(bench.device.cycles().is_empty(), "nothing runs before the answer");
    bench
        .served
        .actors()
        .answer(&CallContext::local(), approval.id, AnswerOwned::Once)
        .await
        .expect("the person answers");
    let result = call.await.expect("the call's task").expect("the tool answers");
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let cycles = bench.device.cycles();
    assert_eq!(cycles.len(), 1);
    assert!(cycles[0].principal.is_some(), "the cycle ran for the approver");
}

#[tokio::test(start_paused = true)]
async fn a_refusal_reaches_the_agent_with_its_reason() {
    let mut bench = Bench::new().await;
    let peer = bench.client.peer().clone();
    let call = tokio::spawn(async move { peer.call_tool(params("execute", cycle())).await });
    bench.notes.recv().await.expect("a progress notification");
    let approval = bench.pending().await.remove(0);
    let why = MaxLen::new("not while the scope records".to_owned()).expect("a short reason");
    let answer = AnswerOwned::Refuse { why };
    bench
        .served
        .actors()
        .answer(&CallContext::local(), approval.id, answer)
        .await
        .expect("the person answers");
    let result = call.await.expect("the call's task").expect("the tool answers");
    assert_eq!(result.is_error, Some(true));
    let text = crate::text(&result);
    assert!(text.contains("refused by roman") && text.contains("not while the scope records"), "{text}");
    assert!(bench.device.cycles().is_empty());
}

/// Q4: the agent disconnects while it waits; the approval is withdrawn and nothing runs.
#[tokio::test(start_paused = true)]
async fn a_disconnect_withdraws_the_approval() {
    let mut bench = Bench::new().await;
    let peer = bench.client.peer().clone();
    let call = tokio::spawn(async move { peer.call_tool(params("execute", cycle())).await });
    bench.notes.recv().await.expect("a progress notification");
    let approval = bench.pending().await.remove(0);
    call.abort();
    bench.client.cancel().await.expect("the client closes");
    bench.face.await.expect("the face's task").expect("the session ends cleanly");
    let filter = sw_api::sw_actors_api::ApprovalFilter { actor: None, pending: false };
    let all = bench.served.actors().approvals(&CallContext::local(), filter).await.expect("readable").into_inner();
    let state = &all.iter().find(|a| a.id == approval.id).expect("the approval is kept").state;
    assert_eq!(*state, ApprovalStateOwned::Withdrawn);
    let me = bench.served.actors().list(&CallContext::local()).await.expect("readable").into_inner();
    assert!(me.iter().all(|actor| actor.name.as_str() != "claude-code#1"), "the agent left: {me:?}");
    assert!(bench.device.cycles().is_empty());
}
