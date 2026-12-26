//! What an agent of another PC may change for the projects and the person beside it, over loopback.

use crate::reach::{ask, far, on_files, saved, says_yes, script};
use crate::{Bench, Client, until};
use serde_json::{Value, json};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{AnswerOwned, DeviceKeyOwned, RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_devices_api::{DeviceState, Hub as _};
use sw_api::sw_session_api::Session as _;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// Records the first console of the device under `role` in the person's project.
pub(crate) async fn records(bench: &Bench, role: &str) {
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).expect("short")),
        path: MaxLen::new("console[0].received".to_owned()).expect("short"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one")),
        onto: RecordOntoOwned::Gathering,
    };
    let served = bench.commands.clone().served();
    served.capture().record(&CallContext::local(), spec).await.expect("it records");
    assert!(bench.commands.any_records(), "it records");
}

/// Waits until a call at `path` is held for the person, and refuses it. Its agent may ask again at once.
pub(crate) async fn says_no(bench: &Bench, path: &str) {
    until(path, || bench.waiting() == 1).await;
    let (actors, now) = (bench.commands.actors(), bench.commands.now());
    let waiting = actors.approvals(ApprovalFilter { actor: None, pending: true }, now);
    assert_eq!(waiting[0].path.as_str(), path);
    let no = AnswerOwned::Refuse { why: MaxLen::new("it records".to_owned()).expect("short") };
    actors.answer(sw_actors::Connection::LOCAL, waiting[0].id, no, now).expect("answered");
    for actor in actors.list() {
        actors.resume(sw_actors::Connection::LOCAL, actor.id).expect("it is known");
    }
}

/// Calls `path` with `args`, which must wait for the person, who refuses it.
pub(crate) async fn is_asked(bench: &Bench, client: &Client, (path, args): (&str, Value)) {
    let ((is_error, answer), ()) = tokio::join!(ask(client, "execute", path, args), says_no(bench, path));
    assert!(is_error || answer.contains("Err"), "{path}: {answer}");
}

/// Plugs the Portwright `serial` into `hub` and connects it; its role and key.
pub(crate) async fn connected(bench: &Bench, hub: &FakeHub, serial: &str) -> (RoleOwned, DeviceKeyOwned) {
    let key = hub.plug("portwright", serial, Arc::new(FakePortwright::new()));
    let (person, served) = (CallContext::local(), bench.commands.clone().served());
    let found = served.hub().devices(&person).await.expect("the hub runs").into_inner();
    let device = found.into_iter().find(|device| device.key.0.as_str() == key).expect("it is found");
    let role = device.role.expect("named as it arrived");
    served.hub().connect(&person, role.clone()).await.expect("it opens");
    (role, device.key)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_another_project_records_stays_connected() {
    let bench = Bench::new();
    let hub = Arc::new(FakeHub::new());
    bench.commands.use_hub(hub.clone());
    let (client, _host, _shown, _door) = far(&bench).await;
    let person = CallContext::local();
    let served = bench.commands.clone().served();
    let name = MaxLen::new("other project".to_owned()).expect("short");
    let other = served.session().new(&person, name).await.expect("made");
    assert_eq!(bench.commands.focused(), other, "the person works in the other project");
    let (role, key) = connected(&bench, &hub, "B1").await;
    let (free, _) = connected(&bench, &hub, "B2").await;
    records(&bench, role.0.as_str()).await;

    let (role, free) = (role.0.as_str(), free.0.as_str());
    let calls = [
        ("hub.disconnect", json!({ "role": role })),
        ("hub.connect", json!({ "role": role })),
        ("hub.move_to", json!({ "role": role, "to": "Hub" })),
        ("hub.remove", json!({ "role": role })),
        ("hub.bind", json!({ "role": role, "device": key.0.as_str() })),
        ("hub.bind", json!({ "role": free, "device": key.0.as_str() })),
    ];
    for call in calls {
        is_asked(&bench, &client, call).await;
    }
    script(&client, &format!("hub.disconnect({role:?});")).await;
    says_no(&bench, "hub.disconnect").await;
    let devices = served.hub().devices(&person).await.expect("the hub runs").into_inner();
    let recorded = devices.iter().find(|device| device.key == key).expect("it is there");
    assert_eq!(
        (recorded.state, recorded.role.as_ref().map(|role| role.0.as_str())),
        (DeviceState::Open, Some(role))
    );
    assert!(bench.commands.any_records());

    let (is_error, answer) = ask(&client, "execute", "hub.disconnect", json!({ "role": free })).await;
    assert!(!is_error && !answer.contains("Err"), "one nobody records is not asked about: {answer}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_that_records_stays_open() {
    let bench = on_files();
    bench.commands.mount("pw0", bench.device.clone()).expect("pw0 is a role");
    let (client, _host, _shown, _door) = far(&bench).await;
    records(&bench, "pw0").await;
    saved(&bench, &bench.folder.path().join("bench.wwt")).await;
    is_asked(&bench, &client, ("session.project.close", json!({}))).await;
    is_asked(&bench, &client, ("session.project.discard_and_close", json!({}))).await;
    assert!(bench.commands.any_records(), "it records on");
    let (_, ()) = tokio::join!(ask(&client, "execute", "session.project.discard_and_close", json!({})), says_yes(&bench));
    until("the person's yes closes it", || !bench.commands.any_records()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_person_still_opens_a_project() {
    let bench = Bench::new();
    let (client, _host, _shown, _door) = far(&bench).await;
    let mut made = 0;
    let refused = loop {
        let (is_error, answer) = ask(&client, "execute", "session.new", json!({ "name": format!("p{made}") })).await;
        if is_error || answer.contains("Err") {
            break answer;
        }
        made += 1;
        assert!(made < 40, "no end to the projects of an agent");
    };
    assert!(made > 1 && refused.contains("TooMany"), "{made}: {refused}");
    let name = MaxLen::new("mine".to_owned()).expect("short");
    let mine = bench.commands.clone().served().session().new(&CallContext::local(), name).await;
    assert!(mine.is_ok(), "no room after {made} projects of the agent: {mine:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_all_projects_share_is_the_persons_to_change_while_another_records() {
    let bench = Bench::new();
    let (client, _host, _shown, _door) = far(&bench).await;
    let own = bench.commands.focused();
    let name = MaxLen::new("other project".to_owned()).expect("short");
    let other = bench.commands.clone().served().session().new(&CallContext::local(), name).await.expect("made");
    let colour = async |of: u32| ask(&client, "execute", "session.set_colour", json!({ "session": of, "index": 3 })).await;
    let (theirs, its) = (colour(other.0).await, colour(own.0).await);
    assert!(theirs.0 || theirs.1.contains("Err"), "another project keeps its colour: {theirs:?}");
    assert!(!its.0 && its.1.contains("Ok"), "its own takes one: {its:?}");
    bench.commands.mount("pw0", bench.device.clone()).expect("pw0 is a role");
    records(&bench, "pw0").await;
    is_asked(&bench, &client, ("layouts.load", json!({ "name": "bench" }))).await;
    let takes = json!({
        "source": { "role": "mic", "path": "samples" },
        "layout": { "spread": "Together", "onto": "New", "off": [] },
    });
    is_asked(&bench, &client, ("session.sources.lay_out", takes)).await;
    let mic = json!({ "role": "mic", "path": "samples" });
    is_asked(&bench, &client, ("session.inputs.when_back", json!({ "source": mic, "then": "Wait" }))).await;
    let format = json!({ "rate": 48_000_000, "bits": 24, "block": "Default" });
    is_asked(&bench, &client, ("session.inputs.set_format", json!({ "source": mic, "format": format }))).await;
}
