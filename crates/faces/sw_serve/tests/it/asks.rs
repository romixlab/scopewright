//! What an agent of another PC is asked about each time, whatever the person granted, and how often it may ask, over
//! loopback.

use crate::acts::{connected, is_asked, records};
use crate::reach::{ask, far, on_files, saved};
use crate::{Bench, Client, until};
use core::time::Duration;
use serde_json::{Value, json};
use std::sync::Arc;
use sw_actors::Connection;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::{ActorsError, ApprovalFilter};
use sw_api::sw_api_types::{AnswerOwned, ApprovalOwned, DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned};
use sw_api::sw_devices_api::{DeviceState, Hub as _};
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_commands::CountingUpdater;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The one call that waits for the person.
async fn waiting(bench: &Bench) -> ApprovalOwned {
    until("a call waits", || bench.waiting() == 1).await;
    let filter = ApprovalFilter { actor: None, pending: true };
    bench.commands.actors().approvals(filter, bench.commands.now()).remove(0)
}

/// Grants the agent of `client` the `effects` on the app for the session: the question about a layout makes no such grant, so the person
/// makes it.
async fn granted(bench: &Bench, client: &Client, effects: Effects) {
    let answers = async {
        let (actors, asked) = (bench.commands.actors(), waiting(bench).await);
        let ends = GrantEnd::SessionEnd;
        let now = bench.commands.now();
        assert_eq!(asked.grants, None, "the question says that it grants nothing");
        let granted = actors.answer(Connection::LOCAL, asked.id, AnswerOwned::Grant { ends }, now);
        assert_eq!(granted, Err(ActorsError::AsksEachTime));
        let spec = GrantSpecOwned { actor: asked.actor, device: DeviceMatchOwned::App, effects, ends };
        actors.grant(Connection::LOCAL, spec, now).expect("granted");
        actors.answer(Connection::LOCAL, asked.id, AnswerOwned::Once, now).expect("answered");
    };
    tokio::join!(ask(client, "execute", "layouts.load", json!({ "name": "bench" })), answers);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grant_for_the_session_ends_no_recording() {
    let bench = on_files();
    bench.commands.mount("pw0", bench.device.clone()).expect("pw0 is a role");
    let (client, _host, _shown, _door) = far(&bench).await;
    records(&bench, "pw0").await;
    saved(&bench, &bench.folder.path().join("bench.wwt")).await;
    granted(&bench, &client, Effects::EDIT).await;
    for path in ["session.project.close", "session.project.discard_and_close"] {
        is_asked(&bench, &client, (path, json!({}))).await;
        assert!(bench.commands.any_records(), "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grant_for_the_session_cuts_no_device_of_another_project() {
    let bench = Bench::new();
    let hub = Arc::new(sw_devices::FakeHub::new());
    bench.commands.use_hub(hub.clone());
    let (client, _host, _shown, _door) = far(&bench).await;
    let (person, served) = (CallContext::local(), bench.commands.clone().served());
    let name = MaxLen::new("other project".to_owned()).expect("short");
    served.session().new(&person, name).await.expect("made");
    let (role, _) = connected(&bench, &hub, "B1").await;
    records(&bench, role.0.as_str()).await;
    granted(&bench, &client, Effects::EDIT).await;
    is_asked(&bench, &client, ("hub.disconnect", json!({ "role": role.0.as_str() }))).await;
    let state = served.hub().devices(&person).await.expect("the hub runs")[0].state;
    assert_eq!(state, DeviceState::Open);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grant_for_the_session_opens_no_other_project() {
    let bench = on_files();
    let projects = bench.folder.path().join("app").join("projects");
    std::fs::create_dir_all(&projects).expect("made");
    saved(&bench, &projects.join("private.wwt")).await;
    let (person, served) = (CallContext::local(), bench.commands.clone().served());
    let name = MaxLen::new("other project".to_owned()).expect("short");
    served.session().new(&person, name).await.expect("made");
    let first = served.session().list(&person).await.expect("listed")[0].id;
    let (client, _host, _shown, _door) = far(&bench).await;
    served.session().attach(&person, first).await.expect("open");
    served.session().project().close(&person).await.expect("closed");
    granted(&bench, &client, Effects::EDIT).await;
    let open = served.session().list(&person).await.expect("listed").len();
    is_asked(&bench, &client, ("session.open", json!({ "path": "private.wwt" }))).await;
    assert_eq!(served.session().list(&person).await.expect("listed").len(), open, "none opened");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grant_of_destructive_restarts_no_app_and_loses_no_recording() {
    let bench = on_files();
    let updater = Arc::new(CountingUpdater::default());
    bench.commands.use_updater(updater.clone());
    bench.commands.mount("pw0", bench.device.clone()).expect("pw0 is a role");
    let (client, _host, _shown, _door) = far(&bench).await;
    records(&bench, "pw0").await;
    granted(&bench, &client, Effects::DESTRUCTIVE | Effects::PERSIST).await;
    let calls = [
        ("updates.restart", json!({ "anyway": true })),
        ("session.discard_untitled", json!({ "path": "private.wwt" })),
        ("session.tapes.remove", json!({ "tape": 1 })),
    ];
    for call in calls {
        is_asked(&bench, &client, call).await;
    }
    assert_eq!(updater.restarts(), 0);
    assert!(bench.commands.any_records(), "it records on");
    let delete = ask(&client, "execute", "layouts.delete", json!({ "name": "none" }));
    tokio::time::timeout(Duration::from_secs(60), delete)
        .await
        .expect("the grant covers it, so nobody is asked");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_agent_does_not_ask_again_at_once() {
    let bench = Bench::new();
    let (client, _host, _shown, _door) = far(&bench).await;
    let args: Value = json!({ "name": "bench" });
    let no = async {
        let asked = waiting(&bench).await;
        let no = AnswerOwned::Refuse { why: MaxLen::new("no".to_owned()).expect("short") };
        bench
            .commands
            .actors()
            .answer(Connection::LOCAL, asked.id, no, bench.commands.now())
            .expect("answered");
        asked.actor
    };
    let (_, agent) = tokio::join!(ask(&client, "execute", "layouts.load", args.clone()), no);
    let other = json!({ "name": "another" });
    let (_, answer) = ask(&client, "execute", "layouts.load", other).await;
    assert!(answer.contains("may ask again in"), "refused without a question: {answer}");

    bench.commands.actors().silence(Connection::LOCAL, agent).expect("silenced");
    let (_, answer) = ask(&client, "execute", "session.open", json!({ "path": "private.wwt" })).await;
    assert!(answer.contains("lets this actor ask nothing"), "{answer}");
    assert_eq!(bench.waiting(), 0);
    bench.commands.actors().resume(Connection::LOCAL, agent).expect("resumed");
    is_asked(&bench, &client, ("layouts.load", args)).await;
}
