//! What a person allowed stays with the device, the session and the call they saw: a role that gets another device ends
//! it, one unplugged and back keeps it, and a call runs in the project it was asked for or nowhere.

use crate::Bench;
use crate::hub::{key, plug, role};
use crate::record::{of_pw0, record};
use crate::session::name;
use std::sync::Arc;
use sw_actors_api::{Actors as _, ActorsError};
use sw_api::Scopewright as _;
use sw_api_types::{
    ActViewOwned, ActorKind, ActorMatch, AnswerOwned, ApprovalId, Authority, Decision, DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned,
    MarkerKind, OutcomeOwned, PolicyOwned, RuleOwned, SessionId, TapeId,
};
use sw_commands::SESSION;
use sw_devices_api::Hub as _;
use sw_fake_device::{FakePortwright, Hashed, vbus_cycle_args, vbus_cycle_path, vbus_path};
use sw_session_api::{Project as _, Session as _, Tapes as _};
use sw_view_api::View as _;
use tokio::task::JoinHandle;
use wire_weaver::CallContext;
use wire_weaver::authorize::{Access, Authorize as _, Place, Resource, Step, Verdict};
use wire_weaver::call::{CallError, Error, ErrorKind};
use wire_weaver::slot::MountChanged;
use wire_weaver::ww_api::mount::MountNameOwned;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Millis};

const ROLE: &str = "portwright0";

type Cycle = JoinHandle<Result<Vec<u8>, Error>>;

/// The agent cycles VBUS of the device under [ROLE], on its own task.
async fn cycles(bench: &Bench) -> Cycle {
    let named = MountNameOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
    let index = bench
        .served
        .devices_index_of(&Bench::person(), named)
        .await
        .expect("readable")
        .expect("mounted once");
    let served = bench.served.clone();
    tokio::spawn(async move {
        let cx = Bench::agent();
        let slot = served.devices(&cx, index).await?;
        let built_for = slot.api_with_tag(&cx).await?.expect("the device has a model").tag;
        let slot = match built_for {
            Some(tag) => slot.for_tag(tag),
            None => slot,
        };
        let args = vbus_cycle_args(Millis::new(100)).expect("the arguments serialize");
        slot.call(&cx, &vbus_cycle_path(), args).await
    })
}

/// A Portwright of `serial` whose API has a hash, as that of a real one, plugged into the bench's hub; its key.
fn plug_hashed(bench: &Bench, serial: &str) -> (String, Arc<FakePortwright>) {
    let device = Arc::new(FakePortwright::new());
    let key = bench.hub.plug("portwright", serial, Arc::new(Hashed::new(device.clone(), 1)));
    (key, device)
}

/// A Portwright of `serial` whose API has the hash of `hash` in each byte, plugged into the bench's hub; its key.
fn plug_firmware(bench: &Bench, serial: &str, hash: u8) -> (String, Arc<Hashed<FakePortwright>>) {
    let device = Arc::new(Hashed::new(Arc::new(FakePortwright::new()), hash));
    (bench.hub.plug("portwright", serial, device.clone()), device)
}

/// The acts of the agent, oldest first.
async fn agent_acts(bench: &Bench) -> Vec<ActViewOwned> {
    let mut acts = bench.acts().await;
    acts.retain(|act| act.actor == Bench::agent_id());
    acts
}

/// The agent's call, let run by the yes to `approval`, left one act: refused, for the device it was meant for.
async fn is_refused_once(bench: &Bench, approval: ApprovalId) {
    let acts = agent_acts(bench).await;
    let [act] = acts.as_slice() else { panic!("one act: {acts:?}") };
    assert_eq!((act.outcome.clone(), act.via), (OutcomeOwned::Denied, Authority::Approval(approval)));
    assert_eq!(act.role, Some(role(ROLE)));
    assert_eq!(act.path.as_str(), "devices.portwright0.plug.vbus_cycle");
}

/// The person writes a rule: an agent asks before it reads the device under [ROLE].
async fn asks_before_reads(bench: &Bench) {
    let mut rules = vec![RuleOwned {
        actor: ActorMatch::Kind(ActorKind::Agent),
        device: DeviceMatchOwned::Role(role(ROLE)),
        effects: Effects::READ,
        decision: Decision::Ask,
    }];
    rules.extend(sw_actors::default_policy().rules.into_inner());
    let policy = PolicyOwned { rules: MaxLen::new(rules).expect("a few rules") };
    bench.served.actors().set_policy(&Bench::person(), policy).await.expect("the person sets it");
}

/// The device of `key` gets [ROLE] and is connected, by the person.
async fn seat(bench: &Bench, device: &str) {
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.bind(&cx, role(ROLE), key(device)).await.expect("a found device");
    hub.connect(&cx, role(ROLE)).await.expect("bound");
}

async fn grant(bench: &Bench) {
    let spec = GrantSpecOwned {
        actor: Bench::agent_id(),
        device: DeviceMatchOwned::Role(role(ROLE)),
        effects: Effects::ACTUATE,
        ends: GrantEnd::SessionEnd,
    };
    bench.served.actors().grant(&Bench::person(), spec).await.expect("the person grants");
}

async fn grants(bench: &Bench) -> usize {
    bench.served.actors().grants(&Bench::person()).await.expect("readable").len()
}

async fn denied(call: Cycle) -> String {
    let error = call.await.expect("the task ends").expect_err("it does not run");
    assert_eq!(error.kind(), ErrorKind::Denied, "{error}");
    error.to_string()
}

#[tokio::test(start_paused = true)]
async fn a_grant_ends_when_its_role_gets_another_device() {
    let bench = Bench::new();
    let (b1, first) = plug(&bench, "B1");
    seat(&bench, &b1).await;
    grant(&bench).await;
    cycles(&bench).await.await.expect("the task ends").expect("granted");
    assert_eq!(first.cycles().len(), 1);

    let (b2, second) = plug(&bench, "B2");
    let agent = Bench::agent();
    let hub = bench.served.hub();
    hub.remove(&agent, role(ROLE)).await.expect("an edit, not asked");
    hub.bind(&agent, role(ROLE), key(&b2)).await.expect("an edit, not asked");
    hub.connect(&agent, role(ROLE)).await.expect("not asked");
    assert_eq!(grants(&bench).await, 0, "the grant was for the device before");
    let call = cycles(&bench).await;
    let approval = bench.pending().await.remove(0);
    assert_eq!(approval.device.map(|key| key.0.into_inner()), Some(b2), "it asks, for this device");
    assert!(second.cycles().is_empty());
    call.abort();
}

#[tokio::test(start_paused = true)]
async fn a_grant_holds_when_its_device_is_unplugged_and_back() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    seat(&bench, &b1).await;
    grant(&bench).await;
    let hub = bench.served.hub();
    bench.hub.unplug(&b1);
    hub.devices(&Bench::person()).await.expect("the hub runs");
    assert_eq!(grants(&bench).await, 1, "unplugged");
    let (back, device) = plug(&bench, "B1");
    assert_eq!(back, b1);
    seat(&bench, &b1).await;
    cycles(&bench).await.await.expect("the task ends").expect("granted still");
    assert_eq!(device.cycles().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_waiting_call_is_withdrawn_when_its_role_gets_another_device() {
    let bench = Bench::new();
    let (b1, first) = plug(&bench, "B1");
    let (b2, second) = plug(&bench, "B2");
    seat(&bench, &b1).await;
    let call = cycles(&bench).await;
    let approval = bench.pending().await.remove(0);
    seat(&bench, &b2).await;
    let why = denied(call).await;
    assert!(why.contains("another device"), "{why}");
    let late = bench.served.actors().answer(&Bench::person(), approval.id, AnswerOwned::Once).await;
    assert!(matches!(late, Err(CallError::Api(ActorsError::NotPending))), "{late:?}");
    assert!(first.cycles().is_empty() && second.cycles().is_empty());
}

/// The person answers, and before the caller wakes the role has another device with the same firmware.
#[tokio::test(start_paused = true)]
async fn an_approved_call_does_not_run_on_a_device_that_came_since() {
    let bench = Bench::new();
    let (b1, first) = plug_hashed(&bench, "B1");
    let (b2, second) = plug_hashed(&bench, "B2");
    seat(&bench, &b1).await;
    let call = cycles(&bench).await;
    let approval = bench.pending().await.remove(0);
    // Nothing here yields to the caller's task.
    bench
        .served
        .actors()
        .answer(&Bench::person(), approval.id, AnswerOwned::Once)
        .await
        .expect("answered");
    assert!(!call.is_finished());
    seat(&bench, &b2).await;
    assert!(!call.is_finished(), "the caller has not woken");
    let why = denied(call).await;
    assert!(why.contains("another device"), "{why}");
    assert!(first.cycles().is_empty() && second.cycles().is_empty());
    is_refused_once(&bench, approval.id).await;
}

/// The same with two devices whose APIs have no hash: the slot itself refuses, as nothing says that they are the same.
#[tokio::test(start_paused = true)]
async fn an_approved_call_does_not_run_on_another_device_without_a_hash() {
    let bench = Bench::new();
    let (b1, first) = plug(&bench, "B1");
    let (b2, second) = plug(&bench, "B2");
    seat(&bench, &b1).await;
    let call = cycles(&bench).await;
    let approval = bench.pending().await.remove(0);
    let yes = bench.served.actors().answer(&Bench::person(), approval.id, AnswerOwned::Once).await;
    yes.expect("answered");
    seat(&bench, &b2).await;
    let refused = call.await.expect("the task ends").expect_err("it does not run");
    assert!(MountChanged::of(&refused).is_some(), "{refused}");
    assert!(first.cycles().is_empty() && second.cycles().is_empty());
    is_refused_once(&bench, approval.id).await;
}

/// The same with two devices whose APIs have different hashes: the slot compares them and refuses.
#[tokio::test(start_paused = true)]
async fn an_approved_call_does_not_run_on_a_device_with_another_hash() {
    let bench = Bench::new();
    let (b1, first) = plug_firmware(&bench, "B1", 1);
    let (b2, second) = plug_firmware(&bench, "B2", 2);
    seat(&bench, &b1).await;
    let call = cycles(&bench).await;
    let approval = bench.pending().await.remove(0);
    yes(&bench, approval.id).await;
    seat(&bench, &b2).await;
    let refused = call.await.expect("the task ends").expect_err("it does not run");
    assert!(MountChanged::of(&refused).is_some(), "{refused}");
    assert!(!first.asked().contains(&vbus_cycle_path().to_vec()), "{:?}", first.asked());
    assert!(!second.asked().contains(&vbus_cycle_path().to_vec()), "{:?}", second.asked());
    is_refused_once(&bench, approval.id).await;
}

/// The device hears of the call and refuses it, as other firmware runs on it since: it wrote the act, and the slot adds none.
#[tokio::test(start_paused = true)]
async fn a_refusal_the_device_wrote_is_not_told_twice() {
    let bench = Bench::new();
    let (b1, device) = plug_firmware(&bench, "B1", 1);
    seat(&bench, &b1).await;
    let call = cycles(&bench).await;
    let approval = bench.pending().await.remove(0);
    yes(&bench, approval.id).await;
    device.becomes(2);
    let refused = call.await.expect("the task ends").expect_err("it does not run");
    assert!(MountChanged::of(&refused).is_some(), "{refused}");
    let acts = agent_acts(&bench).await;
    let [act] = acts.as_slice() else { panic!("one act: {acts:?}") };
    assert_eq!(act.via, Authority::Approval(approval.id));
    assert!(matches!(act.outcome, OutcomeOwned::Failed { .. }), "{act:?}");
}

/// A read the person is asked about, approved for a device without a hash, finds another one: it leaves no act.
#[tokio::test(start_paused = true)]
async fn an_approved_read_refused_on_another_device_leaves_no_act() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let (b2, _) = plug(&bench, "B2");
    seat(&bench, &b1).await;
    asks_before_reads(&bench).await;
    let named = MountNameOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
    let index = bench.served.devices_index_of(&Bench::person(), named).await;
    let index = index.expect("readable").expect("mounted once");
    let served = bench.served.clone();
    let read = tokio::spawn(async move {
        let cx = Bench::agent();
        served.devices(&cx, index).await?.read(&cx, &vbus_path()).await
    });
    let approval = bench.pending().await.remove(0);
    yes(&bench, approval.id).await;
    seat(&bench, &b2).await;
    let refused = read.await.expect("the task ends").expect_err("it does not run");
    assert!(MountChanged::of(&refused).is_some(), "{refused}");
    assert_eq!(agent_acts(&bench).await, []);
}

/// The person marks session 1, so it stays open, and opens another.
pub(crate) async fn second_session(bench: &Bench) -> SessionId {
    let person = Bench::person();
    let at = crate::edits::time(10);
    bench
        .served
        .view()
        .mark(&person, at, crate::edits::text("in A"), MarkerKind::Note)
        .await
        .expect("put");
    bench.served.session().new(&person, name("bench B")).await.expect("room for one more")
}

/// The agent's call waits in project B, which it goes on to leave.
async fn waits_in_b(bench: &Bench) -> (Cycle, ApprovalId, SessionId) {
    let b = second_session(bench).await;
    bench.served.session().attach(&Bench::agent(), b).await.expect("open");
    let call = bench.agent_cycles();
    let approval = bench.pending().await.remove(0);
    assert_eq!((approval.session, approval.project.as_str()), (Some(b), "bench B"));
    bench.served.session().attach(&Bench::agent(), SESSION).await.expect("open, not asked");
    (call, approval.id, b)
}

async fn yes(bench: &Bench, approval: ApprovalId) {
    bench.served.actors().answer(&Bench::person(), approval, AnswerOwned::Once).await.expect("answered");
}

#[tokio::test(start_paused = true)]
async fn an_approved_call_runs_in_its_project_whatever_its_callers_default_is_since() {
    let bench = Bench::new();
    let (call, approval, b) = waits_in_b(&bench).await;
    yes(&bench, approval).await;
    call.await.expect("the task ends").expect("it runs");
    assert_eq!(bench.device.cycles().len(), 1);
    assert_eq!(bench.acts().await.len(), 1, "the act is in B, which the person shows");
    bench.served.session().attach(&Bench::person(), SESSION).await.expect("open");
    assert_eq!(bench.commands.focused(), SESSION);
    assert_eq!(bench.acts().await, [], "and in no other than {b:?}");
}

#[tokio::test(start_paused = true)]
async fn a_close_withdraws_the_calls_that_wait_for_its_project() {
    let bench = Bench::new();
    let (call, approval, _) = waits_in_b(&bench).await;
    // the person shows B
    bench.served.session().project().discard_and_close(&Bench::person()).await.expect("closed");
    let why = denied(call).await;
    assert!(why.contains("closed"), "{why}");
    let late = bench.served.actors().answer(&Bench::person(), approval, AnswerOwned::Once).await;
    assert!(matches!(late, Err(CallError::Api(ActorsError::NotPending))), "{late:?}");
    assert!(bench.device.cycles().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_approved_call_does_not_run_once_its_project_closed() {
    let bench = Bench::new();
    let (call, approval, _) = waits_in_b(&bench).await;
    yes(&bench, approval).await;
    assert!(!call.is_finished(), "the caller has not woken");
    bench.served.session().project().discard_and_close(&Bench::person()).await.expect("closed");
    let why = denied(call).await;
    assert!(why.contains("closed"), "{why}");
    assert!(bench.device.cycles().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_grant_counts_in_its_project_alone_and_again_after_a_move_and_back() {
    let bench = Bench::new();
    let b = second_session(&bench).await;
    let spec = GrantSpecOwned {
        actor: Bench::agent_id(),
        device: DeviceMatchOwned::Any,
        effects: Effects::ACTUATE,
        ends: GrantEnd::SessionEnd,
    };
    // for the agent's default, not for the project the person shows
    bench.served.actors().grant(&Bench::person(), spec).await.expect("the person grants");
    bench.agent_cycles().await.expect("the task ends").expect("granted");
    let attach = async |to| bench.served.session().attach(&Bench::agent(), to).await.expect("open");
    attach(b).await;
    let call = bench.agent_cycles();
    let asked = bench.pending().await.remove(0);
    assert_eq!(asked.session, Some(b), "another project asks");
    call.abort();
    attach(SESSION).await;
    bench.agent_cycles().await.expect("the task ends").expect("granted still");
    assert_eq!(bench.device.cycles().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn what_all_projects_share_is_asked_about_once_per_program_while_another_records() {
    let bench = Bench::new();
    let (b1, _) = plug(&bench, "B1");
    let label = |cx: CallContext, text: &'static str| {
        let (served, key) = (bench.served.clone(), key(&b1));
        tokio::spawn(async move { served.hub().label(&cx, key, Some(crate::edits::text(text))).await })
    };
    label(Bench::agent(), "first").await.expect("the task ends").expect("not asked: nothing records");
    second_session(&bench).await;
    record(&bench, of_pw0(&["console[0].received"])).await.expect("the person's project records");
    let first = label(Bench::agent(), "left");
    let asked = bench.pending().await.remove(0);
    assert!(asked.once && asked.grants.is_none(), "{asked:?}");
    assert!(!first.is_finished());
    yes(&bench, asked.id).await;
    first.await.expect("the task ends").expect("approved");
    let session = bench.served.session();
    let c = session.new(&Bench::person(), name("bench C")).await.expect("room for one more");
    session.attach(&Bench::agent(), c).await.expect("open");
    label(Bench::agent(), "right")
        .await
        .expect("the task ends")
        .expect("not asked again, in any project");
    label(Bench::person(), "mine").await.expect("the task ends").expect("the person is never asked");
}

#[tokio::test(start_paused = true)]
async fn a_call_whose_arguments_cannot_be_read_can_only_be_refused() {
    let bench = Bench::new();
    let (served, index) = (bench.served.clone(), bench.index);
    let call = tokio::spawn(async move {
        let cx = Bench::agent();
        let slot = served.devices(&cx, index).await?;
        slot.call(&cx, &vbus_cycle_path(), Vec::new()).await
    });
    let approval = bench.pending().await.remove(0);
    assert_ne!(approval.args_hidden, Bytes::new(0), "{:?}", approval.args);
    let person = Bench::person();
    let once = bench.served.actors().answer(&person, approval.id, AnswerOwned::Once).await;
    assert!(matches!(once, Err(CallError::Api(ActorsError::NotWhole))), "{once:?}");
    let why = MaxLen::new("not readable".to_owned()).expect("short");
    bench
        .served
        .actors()
        .answer(&person, approval.id, AnswerOwned::Refuse { why })
        .await
        .expect("refused");
    denied(call).await;
}

/// The context the gate lets the agent's call at `path` run with: that of its default.
fn let_run(bench: &Bench, path: &[&'static str]) -> CallContext {
    let steps: Vec<_> = path.iter().map(|ident| Step::new(ident, 0, None, Effects::DESTRUCTIVE, None)).collect();
    let place = Place::Absolute(Vec::new());
    let resource = Resource::new(Access::Call, &place, None, false, Some(&steps), None);
    let mut cx = Bench::agent();
    match bench.served.hook().check(&cx, &resource) {
        Verdict::AllowFor(project) => {
            cx.principal = Some(project);
            cx
        }
        other => panic!("{path:?}: {other:?}"),
    }
}

/// Each call is let run in the agent's default; before it runs, that is the person's project.
#[tokio::test(start_paused = true)]
async fn a_command_let_run_in_one_project_does_not_run_in_another() {
    let bench = Bench::new();
    second_session(&bench).await;
    let (person, agent) = (Bench::person(), Bench::agent());
    let session = bench.served.session();
    let own = session.new(&agent, name("scratch")).await.expect("room for one more");
    session.attach(&agent, own).await.expect("open");
    let spec = GrantSpecOwned {
        actor: Bench::agent_id(),
        device: DeviceMatchOwned::App,
        effects: Effects::DESTRUCTIVE | Effects::EDIT,
        ends: GrantEnd::SessionEnd,
    };
    bench.served.actors().grant(&person, spec).await.expect("the person grants");
    let open = async || session.list(&person).await.expect("listed").iter().map(|one| one.id).collect::<Vec<_>>();
    let before = open().await;
    let run = bench.commands.session();

    let_run(&bench, &["session", "project", "discard_and_close"]);
    session.attach(&agent, SESSION).await.expect("open");
    let elsewhere = run.project().discard_and_close(&agent).await.expect_err("let run in another").to_string();
    assert!(elsewhere.contains("closed"), "{elsewhere}");
    assert_eq!(open().await, before, "none closed");

    session.attach(&agent, own).await.expect("open");
    let cx = let_run(&bench, &["session", "project", "discard_and_close"]);
    session.attach(&agent, SESSION).await.expect("open");
    run.project().discard_and_close(&cx).await.expect("the one it was let run in");
    let left: Vec<_> = before.into_iter().filter(|id| *id != own).collect();
    assert_eq!(open().await, left);
    let late = run.tapes().remove(&cx, TapeId(1)).await.expect_err("its project is gone").to_string();
    assert!(late.contains("closed"), "{late}");
}
