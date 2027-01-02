//! A person's call that may lose something waits for their answer only on a caller that shows the question where
//! the call was made (DEV-27); every other caller of the person runs it. An agent can neither answer the person's
//! question, nor change the rule, nor pass as such a caller.

use crate::{AGENT, Bench};
use std::time::Duration;
use sw_actors::{JoinError, PERSON_ASKED};
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{ActorMatch, AnswerOwned, Decision, DeviceMatchOwned, Effects, PolicyOwned, RuleOwned};
use sw_commands::ConnectionError;
use sw_fake_device::{StoreCalls, vbus_path};
use sw_session_api::Session as _;
use wire_weaver::call::{Error, ErrorKind};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;

/// The path by ids of the store's item `name` in the fake.
fn store(bench: &Bench, name: &str) -> Vec<u32> {
    let api = wire_weaver::by_path::ByPath::api(bench.device.as_ref()).expect("the fake has a model");
    let store = api.root.items.iter().find(|item| item.ident == "store").expect("a store");
    let level = store.get_as_level(&api).expect("a trait");
    let item = level.items.iter().find(|item| item.ident == name).expect("an item of the store");
    vec![store.id.0, item.id.0]
}

/// Calls the store's `name` with `cx`, on its own task.
fn call(bench: &Bench, cx: CallContext, name: &str) -> tokio::task::JoinHandle<Result<Vec<u8>, Error>> {
    let (served, index, path) = (bench.served.clone(), bench.index, store(bench, name));
    tokio::spawn(async move { served.devices(&cx, index).await?.call(&cx, &path, Vec::new()).await })
}

/// The approvals pending now, after the calls asked.
async fn pending_now(bench: &Bench) -> usize {
    tokio::time::sleep(Duration::from_millis(10)).await;
    let filter = ApprovalFilter { actor: None, pending: true };
    bench.served.actors().approvals(&Bench::person(), filter).await.expect("readable").len()
}

#[tokio::test(start_paused = true)]
async fn the_persons_other_callers_run_what_would_ask() {
    let bench = Bench::new();
    call(&bench, Bench::person(), "erase").await.expect("the task ends").expect("it runs");
    assert_eq!(bench.device.store().calls().erase, 1);
    assert_eq!(pending_now(&bench).await, 0, "nobody would see a question");
}

#[tokio::test(start_paused = true)]
async fn an_asking_caller_holds_what_may_lose_something_until_the_person_answers() {
    let bench = Bench::new();
    let asking = bench.commands.asking().expect("the person's");
    let cx = CallContext::local().with_connection(asking.connection());
    for free in ["announce", "calibrate"] {
        call(&bench, cx, free).await.expect("the task ends").expect("outbound and job run");
    }
    let erase = call(&bench, cx, "erase");
    let approval = bench.pending().await.remove(0);
    assert!(approval.path.as_str().ends_with("store.erase"), "{}", approval.path.as_str());
    assert_eq!(bench.device.store().calls().erase, 0, "held");
    bench
        .served
        .actors()
        .answer(&cx, approval.id, AnswerOwned::Once)
        .await
        .expect("the person answers there");
    erase.await.expect("the task ends").expect("it runs once answered");
    let calls = bench.device.store().calls();
    assert_eq!(calls, StoreCalls { erase: 1, announce: 1, calibrate: 1, ..StoreCalls::default() });
}

#[tokio::test(start_paused = true)]
async fn every_effect_the_person_is_asked_about_holds_on_an_asking_caller() {
    let bench = Bench::new();
    let asking = bench.commands.asking().expect("the person's");
    let cx = CallContext::local().with_connection(asking.connection());
    for name in ["save", "erase", "lock", "reboot"] {
        let held = call(&bench, cx, name);
        assert_eq!(pending_now(&bench).await, 1, "{name} asks");
        held.abort();
        held.await.ok();
    }
    assert_eq!(bench.device.store().calls(), StoreCalls::default(), "none ran");
    let held = Effects::DESTRUCTIVE | Effects::PERMANENT | Effects::RESET | Effects::PERSIST;
    // the fake store has no command that weakens a protection: the policy's own tests cover it
    assert_eq!(PERSON_ASKED, held | Effects::UNPROTECT);
}

#[tokio::test(start_paused = true)]
async fn a_caller_that_leaves_out_persist_asks_about_the_rest() {
    let bench = Bench::new();
    let panel = bench.commands.asking_except(Effects::PERSIST).expect("the person's");
    let view = bench.commands.asking().expect("the person's");
    let on_panel = CallContext::local().with_connection(panel.connection());
    call(&bench, on_panel, "save").await.expect("the task ends").expect("it runs at once");
    assert_eq!(bench.device.store().calls().save, 1);
    let on_view = CallContext::local().with_connection(view.connection());
    for (cx, name) in [(on_view, "save"), (on_panel, "erase"), (on_panel, "lock"), (on_panel, "reboot")] {
        let held = call(&bench, cx, name);
        assert_eq!(pending_now(&bench).await, 1, "{name} asks");
        held.abort();
        held.await.ok();
    }
    assert_eq!(bench.device.store().calls(), StoreCalls { save: 1, ..StoreCalls::default() }, "no other ran");
}

#[tokio::test(start_paused = true)]
async fn the_question_goes_when_its_caller_goes() {
    let bench = Bench::new();
    let asking = bench.commands.asking().expect("the person's");
    let erase = call(&bench, CallContext::local().with_connection(asking.connection()), "erase");
    bench.pending().await;
    drop(asking);
    let error = erase.await.expect("the task ends").expect_err("withdrawn");
    assert_eq!(error.kind(), ErrorKind::Denied);
    assert_eq!(pending_now(&bench).await, 0);
    assert_eq!(bench.device.store().calls().erase, 0);
}

#[tokio::test(start_paused = true)]
async fn a_read_and_a_stream_open_never_ask_a_person() {
    let bench = Bench::new();
    let all = Effects::NAMED.iter().fold(Effects::NONE, |acc, (bit, _)| acc | *bit);
    let rule = RuleOwned {
        actor: ActorMatch::Any,
        device: DeviceMatchOwned::Any,
        effects: all,
        decision: Decision::Ask,
    };
    let policy = PolicyOwned { rules: MaxLen::new(vec![rule]).expect("one rule") };
    bench.served.actors().set_policy(&Bench::person(), policy).await.expect("the person sets it");
    let asking = bench.commands.asking().expect("the person's");
    let cx = CallContext::local().with_connection(asking.connection());
    let slot = bench.served.devices(&cx, bench.index).await.expect("the device");
    slot.read(&cx, &vbus_path()).await.expect("a property read runs");
    slot.open(&cx, &[2], Vec::new()).await.expect("a stream open runs");
    assert_eq!(pending_now(&bench).await, 0);
}

#[tokio::test(start_paused = true)]
async fn an_agent_cannot_answer_the_persons_question() {
    let bench = Bench::new();
    let asking = bench.commands.asking().expect("the person's");
    let erase = call(&bench, CallContext::local().with_connection(asking.connection()), "erase");
    let approval = bench.pending().await.remove(0);
    let answered = bench.served.actors().answer(&Bench::agent(), approval.id, AnswerOwned::Once).await;
    assert!(answered.is_err(), "only a person answers");
    assert_eq!(bench.device.store().calls().erase, 0);
    erase.abort();
}

#[tokio::test(start_paused = true)]
async fn an_agent_cannot_change_the_persons_rule() {
    let bench = Bench::new();
    let mut policy = bench.served.actors().policy(&Bench::agent()).await.expect("readable");
    let mut rules = policy.rules.into_inner();
    rules.retain(|rule| rule.decision != Decision::Ask);
    policy.rules = MaxLen::new(rules).expect("fewer");
    let changed = bench.served.actors().set_policy(&Bench::agent(), policy).await;
    assert!(changed.is_err(), "only a person sets the policy");
    let now = bench.served.actors().policy(&Bench::person()).await.expect("readable");
    assert_eq!(now, sw_actors::default_policy());
}

#[tokio::test(start_paused = true)]
async fn an_agent_cannot_pass_as_an_asking_caller() {
    let bench = Bench::new();
    let refused = bench.commands.on(ConnectionId(AGENT.0)).asking().expect_err("an agent's connection");
    assert_eq!(refused, ConnectionError::Join(JoinError::NotAPerson));
}

/// A panel keeps its asking caller while its window goes to another project: the calls go to the one the window shows.
#[tokio::test(start_paused = true)]
async fn an_asking_caller_follows_its_window_to_another_project() {
    let bench = Bench::new();
    let asking = bench.commands.asking().expect("the person's");
    let cx = CallContext::local().with_connection(asking.connection());
    let b = crate::moved::second_session(&bench).await;
    bench.served.session().attach(&Bench::person(), b).await.expect("open");
    asking.follow(&bench.commands);
    let erase = call(&bench, cx, "erase");
    let approval = bench.pending().await.remove(0);
    assert_eq!(approval.session, Some(b), "the question is of the project that the window shows");
    erase.abort();
}
