//! A call that ends a recording runs on what the gate saw as it judged it: a recording that began since is not cut, and the
//! caller is told to ask again (PLAT-8, DEV-27).

use crate::Bench;
use crate::hub::{key, plug, role};
use crate::moved::{let_run, second_session};
use crate::record::{of_pw0, record, sources};
use crate::session::name;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned, SessionId, TapeRun};
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_commands::SESSION;
use sw_devices_api::{DeviceState, Hub as _};
use sw_layouts_api::Layouts as _;
use sw_session_api::{Project as _, Session as _, Tapes as _};
use wire_weaver::call::{CallError, ErrorKind};
use ww_api::prelude::MaxLen;

/// The one stream of the bench's device that these tests record.
const RECEIVED: &str = "console[0].received";

/// The agent may do anything in the project it has as its default now.
async fn grant_all(bench: &Bench) {
    let spec = GrantSpecOwned {
        actor: Bench::agent_id(),
        device: DeviceMatchOwned::App,
        effects: Effects::DESTRUCTIVE | Effects::EDIT,
        ends: GrantEnd::SessionEnd,
    };
    bench.served.actors().grant(&Bench::person(), spec).await.expect("the person grants");
}

/// A project that the agent made and is in; the agent may do anything there, unasked until another caller acts on it.
async fn agents_own(bench: &Bench) -> SessionId {
    let (session, agent) = (bench.served.session(), Bench::agent());
    let own = session.new(&agent, name("scratch")).await.expect("room for one more");
    session.attach(&agent, own).await.expect("open");
    grant_all(bench).await;
    own
}

/// The person goes to `project` and records there.
async fn records_in(bench: &Bench, project: SessionId) -> TapeRun {
    bench.served.session().attach(&Bench::person(), project).await.expect("open");
    record(bench, of_pw0(&[RECEIVED])).await.expect("it records")
}

/// The call was refused, as a recording began since it was judged.
fn assert_asks_again<T: core::fmt::Debug, E: core::fmt::Debug>(reply: Result<T, CallError<E>>) {
    match reply {
        Err(error) if error.kind() == Some(ErrorKind::Denied) && format!("{error:?}").contains("ask again") => {}
        other => panic!("it is refused with what to do: {other:?}"),
    }
}

/// The recording of the project the person shows goes on.
async fn assert_records(bench: &Bench) {
    let stopped = bench.served.capture().stop(&Bench::person(), None).await.expect("it still records");
    assert!(stopped.ended);
}

#[tokio::test(start_paused = true)]
async fn a_close_does_not_end_a_recording_that_began_since_it_was_judged() {
    let bench = Bench::new();
    let own = agents_own(&bench).await;
    let cx = let_run(&bench, &["session", "project", "discard_and_close"]);
    records_in(&bench, own).await;

    assert_asks_again(bench.commands.session().project().discard_and_close(&cx).await);

    let open = bench.served.session().list(&Bench::person()).await.expect("listed");
    assert!(open.iter().any(|one| one.id == own), "the project stays open");
    assert_records(&bench).await;
    bench
        .served
        .session()
        .project()
        .discard_and_close(&Bench::person())
        .await
        .expect("the person closes it");
}

#[tokio::test(start_paused = true)]
async fn a_tape_is_not_removed_with_a_recording_that_began_since() {
    let bench = Bench::new();
    let own = agents_own(&bench).await;
    let cx = let_run(&bench, &["session", "tapes", "remove"]);
    let at = records_in(&bench, own).await;

    assert_asks_again(bench.commands.session().tapes().remove(&cx, at.tape).await);

    assert_records(&bench).await;
}

/// The person records the device in one project, while the agent's call in another one is on its way to take it.
#[tokio::test(start_paused = true)]
async fn a_device_is_not_taken_from_a_recording_that_began_since() {
    let bench = Bench::new();
    second_session(&bench).await;
    let (person, hub) = (Bench::person(), bench.served.hub());
    let (b1, _device) = plug(&bench, "B1");
    hub.bind(&person, role("dut"), key(&b1)).await.expect("a found device");
    hub.connect(&person, role("dut")).await.expect("it opens");
    bench
        .served
        .layouts()
        .save(&person, MaxLen::new("bench".to_owned()).expect("short"))
        .await
        .expect("saved");
    agents_own(&bench).await;
    let calls = ["bind", "connect", "disconnect", "remove"].map(|call| let_run(&bench, &["hub", call]));
    let load = let_run(&bench, &["layouts", "load"]);
    bench.served.session().attach(&person, SESSION).await.expect("open");
    let spec = RecordSpecOwned {
        sources: Some(sources("dut", &[RECEIVED])),
        onto: RecordOntoOwned::Gathering,
    };
    record(&bench, spec).await.expect("it records");

    let run = bench.commands.hub();
    let [bind, connect, disconnect, remove] = calls;
    assert_asks_again(run.bind(&bind, role("other"), key(&b1)).await);
    assert_asks_again(run.connect(&connect, role("dut")).await);
    assert_asks_again(run.disconnect(&disconnect, role("dut")).await);
    assert_asks_again(run.remove(&remove, role("dut")).await);
    assert_asks_again(bench.commands.layouts().load(&load, MaxLen::new("bench".to_owned()).expect("short")).await);

    let devices = hub.devices(&person).await.expect("the hub runs");
    assert_eq!(devices[0].state, DeviceState::Open, "nobody took it");
    assert_eq!(devices[0].role, Some(role("dut")));
    assert_records(&bench).await;
}
