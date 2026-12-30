//! What a device's levels do without a program (DEV-38): the person alone lets one keep going; how long it waits for a ping
//! and a stop follow the grants, as any setting a device keeps.
//!
//! Most tests choose through `set_level` on older firmware, where the app tells the two apart by the arguments; the last
//! ones through the methods for one part, where the device's API does.

use crate::Bench;
use std::sync::Arc;
use std::time::Duration;
use sw_actors::default_policy;
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, ActorMatch, AnswerOwned, ApprovalOwned, Decision, DeviceMatchOwned, Effects, PolicyOwned, RuleOwned};
use sw_fake_device::FakeBench;
use tokio::task::JoinHandle;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, encode};
use wire_weaver::call::{Error, ErrorKind};
use wire_weaver::shrink_wrap::UNib32;
use ww_api::prelude::MaxLen;
use ww_lifecycle::{HoldTime, WithoutHost};

const HALF_SECOND: HoldTime = HoldTime::new(UNib32(500));

/// The session's bench with a [FakeBench] under role `bench0`.
struct Levels {
    bench: Bench,
    device: Arc<FakeBench>,
    index: u32,
}

impl Levels {
    /// A device with older firmware, whose `set_level` takes both parts at once.
    fn new() -> Self {
        Self::on(FakeBench::choosing_at_once())
    }

    fn on(device: FakeBench) -> Self {
        let bench = Bench::new();
        let device = Arc::new(device);
        let index = bench.commands.mount("bench0", device.clone()).expect("bench0 is a role");
        Self { bench, device, index }
    }

    /// Calls the lifecycle level's `name` with `args` as `cx`, on its own task.
    fn call(&self, cx: CallContext, name: &str, args: Vec<u8>) -> JoinHandle<Result<Vec<u8>, Error>> {
        let api = self.device.api().expect("the fake has a model");
        let level = api.root.items.iter().find(|item| item.ident == "lifecycle").expect("the level");
        let items = level.get_as_level(&api).expect("a trait");
        let item = items.items.iter().find(|item| item.ident == name).expect("an item of the level");
        let (served, index, path) = (self.bench.served.clone(), self.index, vec![level.id.0, item.id.0]);
        tokio::spawn(async move { served.devices(&cx, index).await?.call(&cx, &path, args).await })
    }

    /// Chooses `time` and `without_host` for `supply[1]` as `cx`.
    fn choose(&self, cx: CallContext, time: Option<HoldTime>, without_host: WithoutHost) -> JoinHandle<Result<Vec<u8>, Error>> {
        let api = self.device.api().expect("the fake has a model");
        let [supply, _] = FakeBench::levels(&api);
        self.call(cx, "set_level", encode(&(supply, time, without_host)).expect("the arguments encode"))
    }

    /// Calls `name`, which takes a level alone, for `supply[1]` as `cx`.
    fn choose_part(&self, cx: CallContext, name: &str) -> JoinHandle<Result<Vec<u8>, Error>> {
        let [supply, _] = FakeBench::levels(&self.device.api().expect("the fake has a model"));
        self.call(cx, name, encode(&supply).expect("the argument encodes"))
    }

    /// What counts for `supply[1]`.
    fn supply(&self) -> (Option<HoldTime>, WithoutHost) {
        self.device.chosen().remove(0)
    }

    /// The approvals pending once the calls had time to ask.
    async fn asked(&self) -> Vec<ApprovalOwned> {
        tokio::time::sleep(Duration::from_millis(10)).await;
        let filter = ApprovalFilter { actor: None, pending: true };
        self.bench.served.actors().approvals(&Bench::person(), filter).await.expect("readable").into_inner()
    }

    /// Lets agents change what a device keeps, before the rules of the policy as it comes.
    async fn allow_agents_persist(&self) {
        let rule = RuleOwned {
            actor: ActorMatch::Kind(ActorKind::Agent),
            device: DeviceMatchOwned::Any,
            effects: Effects::PERSIST,
            decision: Decision::Allow,
        };
        let rules = [vec![rule], default_policy().rules.into_inner()].concat();
        let policy = PolicyOwned { rules: MaxLen::new(rules).expect("room for one more") };
        self.bench.served.actors().set_policy(&Bench::person(), policy).await.expect("the person sets it");
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_is_refused_keep_going_also_where_it_may_persist() {
    let levels = Levels::new();
    for _ in ["as the policy comes", "where agents may persist"] {
        let error = levels
            .choose(Bench::agent(), None, WithoutHost::KeepGoing)
            .await
            .expect("the task ends")
            .expect_err("refused");
        assert_eq!(error.kind(), ErrorKind::Denied, "{error}");
        levels.allow_agents_persist().await;
    }
    assert_eq!(levels.supply(), (None, WithoutHost::Stop));
    assert!(levels.asked().await.is_empty(), "a question would let the person wave it through");
}

#[tokio::test(start_paused = true)]
async fn an_agents_hold_time_asks_as_any_setting_kept_does() {
    let levels = Levels::new();
    let call = levels.choose(Bench::agent(), Some(HALF_SECOND), WithoutHost::Stop);
    let asked = levels.bench.pending().await.remove(0);
    assert_eq!(asked.path.as_str(), "devices.bench0.lifecycle.set_level");
    assert!(!asked.effects.contains(Effects::UNPROTECT), "{:?}", asked.effects);
    assert_eq!(levels.supply(), (None, WithoutHost::Stop), "held until the answer");
    let answered = levels.bench.served.actors().answer(&Bench::person(), asked.id, AnswerOwned::Once).await;
    answered.expect("the person answers");
    call.await.expect("the task ends").expect("it runs");
    assert_eq!(levels.supply(), (Some(HALF_SECOND), WithoutHost::Stop));
}

#[tokio::test(start_paused = true)]
async fn a_grant_lets_an_agent_set_hold_times_unasked() {
    let levels = Levels::new();
    levels.allow_agents_persist().await;
    let done = levels.choose(Bench::agent(), Some(HALF_SECOND), WithoutHost::Stop).await.expect("the task ends");
    done.expect("it runs unasked");
    assert_eq!(levels.supply(), (Some(HALF_SECOND), WithoutHost::Stop));
}

#[tokio::test(start_paused = true)]
async fn an_agent_cannot_hide_keep_going_in_arguments_that_do_not_read() {
    let levels = Levels::new();
    levels.allow_agents_persist().await;
    let error = levels
        .call(Bench::agent(), "set_level", vec![0xff])
        .await
        .expect("the task ends")
        .expect_err("refused");
    assert_eq!(error.kind(), ErrorKind::Denied, "{error}");
}

#[tokio::test(start_paused = true)]
async fn the_persons_panel_asks_about_keep_going_alone() {
    let levels = Levels::new();
    let panel = levels.bench.commands.asking_except(Effects::PERSIST).expect("the person's");
    let cx = CallContext::local().with_connection(panel.connection());
    levels
        .choose(cx, Some(HALF_SECOND), WithoutHost::Stop)
        .await
        .expect("the task ends")
        .expect("it runs at once");
    let keeps = levels.choose(cx, None, WithoutHost::KeepGoing);
    let asked = levels.asked().await;
    let [question] = asked.as_slice() else {
        panic!("one question: {asked:?}")
    };
    assert!(question.effects.contains(Effects::UNPROTECT));
    assert_eq!(levels.supply(), (Some(HALF_SECOND), WithoutHost::Stop), "held");
    let answered = levels.bench.served.actors().answer(&cx, question.id, AnswerOwned::Once).await;
    answered.expect("the person answers there");
    keeps.await.expect("the task ends").expect("it runs once answered");
    assert_eq!(levels.supply(), (None, WithoutHost::KeepGoing));
}

#[tokio::test(start_paused = true)]
async fn each_part_has_its_own_effects_where_the_device_has_a_method_for_it() {
    let levels = Levels::on(FakeBench::new());
    levels.allow_agents_persist().await;
    let [supply, _] = FakeBench::levels(&levels.device.api().expect("the fake has a model"));
    let time = encode(&(supply, Some(HALF_SECOND))).expect("the arguments encode");
    let done = levels.call(Bench::agent(), "set_time", time).await.expect("the task ends");
    done.expect("a time runs unasked");
    let done = levels.choose_part(Bench::agent(), "stop_without_host").await.expect("the task ends");
    done.expect("so does a stop");
    assert_eq!(levels.supply(), (Some(HALF_SECOND), WithoutHost::Stop));

    let keeps = levels.choose_part(Bench::agent(), "keep_going_without_host").await.expect("the task ends");
    assert_eq!(keeps.expect_err("refused").kind(), ErrorKind::Denied);
    assert_eq!(levels.supply(), (Some(HALF_SECOND), WithoutHost::Stop), "nothing changed");
}

#[tokio::test(start_paused = true)]
async fn set_level_counts_as_declared_where_the_device_has_a_method_for_each_part() {
    let levels = Levels::on(FakeBench::new());
    levels.allow_agents_persist().await;
    let stops = levels.choose(Bench::agent(), Some(HALF_SECOND), WithoutHost::Stop).await.expect("the task ends");
    assert_eq!(stops.expect_err("refused").kind(), ErrorKind::Denied);
    assert_eq!(levels.supply(), (None, WithoutHost::Stop));
}
