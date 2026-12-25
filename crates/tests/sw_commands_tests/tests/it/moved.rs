//! What a person allowed stays with the device, the session and the call they saw: a role that gets another device ends
//! it, one unplugged and back keeps it, and a call whose caller changed session does not run.

use crate::hub::{key, plug, role};
use crate::session::name;
use crate::{AGENT, Bench};
use sw_actors_api::{Actors as _, ActorsError};
use sw_api::Scopewright as _;
use sw_api_types::{AnswerOwned, Authority, DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned, MarkerKind, OutcomeOwned, TapeId};
use sw_commands::SESSION;
use sw_devices_api::Hub as _;
use sw_fake_device::{vbus_cycle_args, vbus_cycle_path};
use sw_session_api::{Project as _, Session as _, SessionError, Tapes as _};
use sw_view_api::View as _;
use tokio::task::JoinHandle;
use wire_weaver::authorize::{Access, Authorize as _, Place, Resource, Step, Verdict};
use wire_weaver::call::{CallError, Error, ErrorKind};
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
        let args = vbus_cycle_args(Millis::new(100)).expect("the arguments serialize");
        slot.call(&cx, &vbus_cycle_path(), args).await
    })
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

/// The person answers, and before the caller wakes the role has another device.
#[tokio::test(start_paused = true)]
async fn an_approved_call_does_not_run_on_a_device_that_came_since() {
    let bench = Bench::new();
    let (b1, first) = plug(&bench, "B1");
    let (b2, second) = plug(&bench, "B2");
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
    let acts = bench.acts().await;
    let act = acts.iter().find(|act| act.actor == Bench::agent_id()).expect("it leaves an act");
    assert_eq!((act.outcome.clone(), act.via), (OutcomeOwned::Denied, Authority::Approval(approval.id)));
}

/// The person marks session 1, so it stays open, and opens another.
async fn second_session(bench: &Bench) -> sw_api_types::SessionId {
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

#[tokio::test(start_paused = true)]
async fn an_approval_names_its_project_and_an_attach_withdraws_it() {
    let bench = Bench::new();
    let b = second_session(&bench).await;
    let agent = Bench::agent();
    bench.served.session().attach(&agent, b).await.expect("open");
    let call = bench.agent_cycles();
    let approval = bench.pending().await.remove(0);
    assert_eq!((approval.session, approval.project.as_str()), (b, "bench B"));

    bench.served.session().attach(&agent, SESSION).await.expect("open, not asked");
    let why = denied(call).await;
    assert!(why.contains("another session"), "{why}");
    assert!(bench.device.cycles().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_approved_call_does_not_run_in_a_session_its_caller_moved_to_since() {
    let bench = Bench::new();
    let b = second_session(&bench).await;
    let agent = Bench::agent();
    bench.served.session().attach(&agent, b).await.expect("open");
    let call = bench.agent_cycles();
    let approval = bench.pending().await.remove(0);
    bench
        .served
        .actors()
        .answer(&Bench::person(), approval.id, AnswerOwned::Once)
        .await
        .expect("answered");
    bench.served.session().attach(&agent, SESSION).await.expect("open");
    let why = denied(call).await;
    assert!(why.contains("another session"), "{why}");
    assert!(bench.device.cycles().is_empty());
    assert_eq!(AGENT.0, agent.connection.0);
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

/// The gate lets the agent's call at `path` run in the project it is on.
fn let_run(bench: &Bench, path: &[&'static str]) {
    let steps: Vec<_> = path.iter().map(|ident| Step::new(ident, 0, None, Effects::DESTRUCTIVE, None)).collect();
    let place = Place::Absolute(Vec::new());
    let resource = Resource::new(Access::Call, &place, None, false, Some(&steps), None);
    let verdict = bench.served.hook().check(&Bench::agent(), &resource);
    assert!(matches!(verdict, Verdict::Allow), "{path:?}: {verdict:?}");
}

/// `answer` refuses the call because its caller is on another session.
fn moved(answer: Result<(), CallError<SessionError>>) {
    let error = answer.expect_err("it does not run");
    assert!(error.to_string().contains("another session"), "{error}");
}

/// Each call is let run in the agent's own project; before it runs, the agent is on the person's.
#[tokio::test(start_paused = true)]
async fn a_command_let_run_in_one_project_does_not_run_in_another() {
    let bench = Bench::new();
    second_session(&bench).await;
    let (person, agent) = (Bench::person(), Bench::agent());
    let spec = GrantSpecOwned {
        actor: Bench::agent_id(),
        device: DeviceMatchOwned::App,
        effects: Effects::DESTRUCTIVE | Effects::EDIT,
        ends: GrantEnd::SessionEnd,
    };
    bench.served.actors().grant(&person, spec).await.expect("the person grants");
    let session = bench.served.session();
    let own = session.new(&agent, name("scratch")).await.expect("room for one more");
    // An untouched project would close once the agent leaves it.
    let at = crate::edits::time(10);
    bench
        .served
        .view()
        .mark(&agent, at, crate::edits::text("mine"), MarkerKind::Note)
        .await
        .expect("put");
    let open = session.list(&person).await.expect("listed").len();
    let run = bench.commands.session();

    let_run(&bench, &["session", "project", "discard_and_close"]);
    session.attach(&agent, SESSION).await.expect("open");
    moved(run.project().discard_and_close(&agent).await);

    session.attach(&agent, own).await.expect("open");
    let_run(&bench, &["session", "project", "close"]);
    session.attach(&agent, SESSION).await.expect("open");
    moved(run.project().close(&agent).await);

    session.attach(&agent, own).await.expect("open");
    let_run(&bench, &["session", "tapes", "remove"]);
    session.attach(&agent, SESSION).await.expect("open");
    moved(run.tapes().remove(&agent, TapeId(1)).await);
    assert_eq!(session.list(&person).await.expect("listed").len(), open, "none closed");

    session.attach(&agent, own).await.expect("open");
    session.project().discard_and_close(&agent).await.expect("its own, where it was let run");
}
