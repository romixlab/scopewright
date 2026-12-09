//! The other ways a held call ends: refused, expired, the agent stopped or gone, the caller gave up, and a grant
//! that lets the next call run without asking.

use crate::{AGENT, Bench};
use std::time::Duration;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{AnswerOwned, Authority, GrantEnd, OutcomeOwned};
use wire_weaver::call::ErrorKind;
use ww_api::prelude::MaxLen;

/// The one act on the Who track.
async fn only_act(bench: &Bench) -> sw_api_types::ActViewOwned {
    let acts = bench.acts().await;
    let [act] = acts.as_slice() else { panic!("one act: {acts:?}") };
    act.clone()
}

#[tokio::test(start_paused = true)]
async fn a_refused_call_is_denied_with_the_reason_and_never_reaches_the_device() {
    let bench = Bench::new();
    let call = bench.agent_cycles();
    let approval = bench.pending().await.remove(0);
    let why = MaxLen::new("not while the board is on the bench".to_owned()).expect("short");
    let answer = AnswerOwned::Refuse { why };
    bench
        .served
        .actors()
        .answer(&Bench::person(), approval.id, answer)
        .await
        .expect("the person answers");

    let error = call.await.expect("the task ends").expect_err("refused");
    assert_eq!(error.kind(), ErrorKind::Denied);
    assert!(error.to_string().contains("not while the board is on the bench"), "{error}");
    assert_eq!(bench.device.cycles().len(), 0);
    let act = only_act(&bench).await;
    assert_eq!(act.actor, Bench::agent_id());
    assert_eq!(act.outcome, OutcomeOwned::Denied);
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_call_times_out_after_five_minutes() {
    let bench = Bench::new();
    let call = bench.agent_cycles();
    let approval = bench.pending().await.remove(0);
    let asked = tokio::time::Instant::now();

    let error = call.await.expect("the task ends").expect_err("timed out");
    assert_eq!(error.kind(), ErrorKind::Denied);
    assert_eq!(asked.elapsed(), Duration::from_secs(300), "it waited the approval's 5 minutes");
    assert_eq!(bench.device.cycles().len(), 0);
    assert_eq!(only_act(&bench).await.outcome, OutcomeOwned::TimedOut);

    let late = bench.served.actors().answer(&Bench::person(), approval.id, AnswerOwned::Once).await;
    assert!(late.is_err(), "an expired approval takes no answer");
}

#[tokio::test(start_paused = true)]
async fn stopping_the_agent_ends_its_held_call() {
    let bench = Bench::new();
    let call = bench.agent_cycles();
    bench.pending().await;
    bench
        .served
        .actors()
        .stop(&Bench::person(), Some(Bench::agent_id()))
        .await
        .expect("the person stops it");

    let error = call.await.expect("the task ends").expect_err("stopped");
    assert_eq!(error.kind(), ErrorKind::Denied);
    assert_eq!(bench.device.cycles().len(), 0);
    assert_eq!(only_act(&bench).await.outcome, OutcomeOwned::Cancelled);

    let again = bench.agent_cycles().await.expect("the task ends").expect_err("a stopped agent is refused");
    assert_eq!(again.kind(), ErrorKind::Denied);
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_leaves_has_its_held_call_withdrawn() {
    let bench = Bench::new();
    let call = bench.agent_cycles();
    bench.pending().await;
    bench.commands.actors().leave(AGENT);

    let error = call.await.expect("the task ends").expect_err("withdrawn");
    assert_eq!(error.kind(), ErrorKind::Denied);
    assert_eq!(bench.device.cycles().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_caller_that_gives_up_withdraws_its_approval() {
    let bench = Bench::new();
    let call = bench.agent_cycles();
    let approval = bench.pending().await.remove(0);
    call.abort();
    assert!(call.await.expect_err("aborted").is_cancelled());

    let filter = sw_actors_api::ApprovalFilter { actor: None, pending: true };
    let pending = bench.served.actors().approvals(&Bench::person(), filter).await.expect("readable");
    assert!(pending.is_empty(), "the approval was withdrawn");
    let late = bench.served.actors().answer(&Bench::person(), approval.id, AnswerOwned::Once).await;
    assert!(late.is_err(), "a withdrawn approval takes no answer");
    assert_eq!(only_act(&bench).await.outcome, OutcomeOwned::Cancelled);
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_grants_lets_the_next_call_run_on_the_grant() {
    let bench = Bench::new();
    let call = bench.agent_cycles();
    let approval = bench.pending().await.remove(0);
    let answer = AnswerOwned::Grant { ends: GrantEnd::SessionEnd };
    bench
        .served
        .actors()
        .answer(&Bench::person(), approval.id, answer)
        .await
        .expect("the person answers");
    call.await.expect("the task ends").expect("the first cycle runs");

    bench.agent_cycles().await.expect("the task ends").expect("the second cycle runs without asking");
    assert_eq!(bench.device.cycles().len(), 2);
    let acts = bench.acts().await;
    let [first, second] = acts.as_slice() else {
        panic!("two acts: {acts:?}")
    };
    assert_eq!(first.via, Authority::Approval(approval.id));
    assert!(matches!(second.via, Authority::Grant(_)), "{:?}", second.via);
    assert_eq!(second.approver, None);
}

#[tokio::test(start_paused = true)]
async fn an_agent_cannot_answer_its_own_approval() {
    let bench = Bench::new();
    let call = bench.agent_cycles();
    let approval = bench.pending().await.remove(0);
    let answered = bench.served.actors().answer(&Bench::agent(), approval.id, AnswerOwned::Once).await;
    assert!(answered.is_err(), "only a person answers");
    call.abort();
}

/// A policy that refuses everything, the person's own calls too, still lets the person answer and restore it: the
/// gate takes the `actors` commands past the policy.
#[tokio::test(start_paused = true)]
async fn a_policy_that_refuses_all_cannot_lock_the_person_out() {
    let bench = Bench::new();
    let call = bench.agent_cycles();
    let approval = bench.pending().await.remove(0);
    let actors = bench.served.actors();
    let nothing = sw_api_types::PolicyOwned { rules: MaxLen::new(Vec::new()).expect("empty") };
    actors.set_policy(&Bench::person(), nothing).await.expect("the person sets it");

    let why = MaxLen::new("not now".to_owned()).expect("short");
    actors
        .answer(&Bench::person(), approval.id, AnswerOwned::Refuse { why })
        .await
        .expect("the person still answers");
    assert_eq!(call.await.expect("the task ends").expect_err("refused").kind(), ErrorKind::Denied);
    actors.stop(&Bench::agent(), None).await.expect("anyone may still stop every agent");
    actors
        .set_policy(&Bench::person(), sw_actors::default_policy())
        .await
        .expect("the person still restores the default");
}
