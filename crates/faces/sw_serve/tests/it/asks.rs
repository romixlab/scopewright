//! What an agent of another PC is asked about each time, whatever the person granted, and how often it may ask, over
//! loopback.

use crate::acts::{connected, is_asked, records, says_no};
use crate::reach::{ask, ended, far, named_script, on_files, saved, script};
use crate::{Bench, Client, until};
use core::time::Duration;
use serde_json::{Value, json};
use std::sync::Arc;
use sw_actors::Connection;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::{ActorsError, ApprovalFilter};
use sw_api::sw_api_types::{ActorKind, AnswerOwned, ApprovalOwned, DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned, SessionId};
use sw_api::sw_capture_api::Capture as _;
use sw_api::sw_devices_api::{DeviceState, Hub as _};
use sw_api::sw_session_api::{Project as _, Session as _, Tapes as _};
use sw_commands::CountingUpdater;
use sw_script_rhai::Rhai;
use sw_serve::McpHost;
use sw_settings::ScriptsSettings;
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
        actors.grant(Connection::LOCAL, (spec, bench.in_front()), now).expect("granted");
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

/// Records a tape in the person's project and ends the recording; the tape's number.
async fn taped(bench: &Bench) -> u32 {
    bench.commands.mount("pw0", bench.device.clone()).expect("pw0 is a role");
    records(bench, "pw0").await;
    let (person, served) = (CallContext::local(), bench.commands.clone().served());
    served.capture().stop(&person, None).await.expect("it stops");
    assert!(!bench.commands.any_records(), "nothing records");
    served.session().tapes().list(&person).await.expect("listed").first().expect("one").tape.0
}

/// The person lets the agent edit and delete on the app in the project in front.
fn lets_delete(bench: &Bench) {
    lets_delete_in(bench, bench.in_front());
}

/// The person lets the agent edit and delete on the app in `project`.
fn lets_delete_in(bench: &Bench, project: sw_actors::Named<'_>) {
    let actors = bench.commands.actors();
    let actor = actors.list().iter().find(|actor| actor.kind == ActorKind::Agent).expect("it joined").id;
    let effects = Effects::DESTRUCTIVE | Effects::EDIT;
    let spec = GrantSpecOwned {
        actor,
        device: DeviceMatchOwned::App,
        effects,
        ends: GrantEnd::SessionEnd,
    };
    actors.grant(Connection::LOCAL, (spec, project), bench.commands.now()).expect("granted");
}

/// An agent of this PC in no tile, which the person lets edit and delete on the app in the project in front.
async fn deleter(bench: &Bench) -> (Client, McpHost) {
    bench.commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    let host = bench.host();
    let client = crate::connect(&host).await;
    lets_delete(bench);
    (client, host)
}

/// Calls `path` with `args`, which must run without a question.
async fn runs(bench: &Bench, client: &Client, (path, args): (&str, Value)) {
    let asked = until("a call waits", || bench.waiting() > 0);
    tokio::select! {
        (is_error, answer) = ask(client, "execute", path, args) => assert!(!is_error, "{path}: {answer}"),
        () = asked => panic!("{path} asks"),
    }
}

/// `client` makes a project and goes there, where the person lets it delete too.
async fn makes(bench: &Bench, client: &Client) -> SessionId {
    runs(bench, client, ("session.new", json!({ "name": "scratch" }))).await;
    let open = bench.commands.clone().served().session().list(&CallContext::local()).await.expect("listed");
    let made = open.last().expect("the newest is last").id;
    runs(bench, client, ("session.attach", json!({ "session": made.0 }))).await;
    let key = sw_actors::ProjectKey { session: made, nth: sw_actors::Nth(0) };
    lets_delete_in(bench, sw_actors::Named { key, name: "scratch" });
    made
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grant_of_destructive_deletes_nothing_of_a_tiles_project() {
    let bench = on_files();
    let (client, _host, _shown, _door) = far(&bench).await;
    let tape = taped(&bench).await;
    granted(&bench, &client, Effects::DESTRUCTIVE | Effects::EDIT).await;
    is_asked(&bench, &client, ("session.project.discard_and_close", json!({}))).await;
    is_asked(&bench, &client, ("session.tapes.remove", json!({ "tape": tape }))).await;
    let left = bench.commands.clone().served().session().tapes().list(&CallContext::local()).await;
    assert_eq!(left.expect("listed").len(), 1, "the tape stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_in_no_tile_deletes_unasked_only_in_a_project_it_made() {
    let bench = on_files();
    let (person, served) = (CallContext::local(), bench.commands.clone().served());
    let tape = taped(&bench).await;
    let theirs = served.session().list(&person).await.expect("listed").first().expect("one").id;
    let (client, _host) = deleter(&bench).await;

    runs(&bench, &client, ("session.new", json!({ "name": "scratch" }))).await;
    runs(&bench, &client, ("session.attach", json!({ "session": theirs.0 }))).await;
    is_asked(&bench, &client, ("session.tapes.remove", json!({ "tape": tape }))).await;
    is_asked(&bench, &client, ("session.project.discard_and_close", json!({}))).await;
    assert_eq!(served.session().tapes().list(&person).await.expect("listed").len(), 1, "the tape stays");

    let open = served.session().list(&person).await.expect("listed").len();
    makes(&bench, &client).await;
    runs(&bench, &client, ("session.project.discard_and_close", json!({}))).await;
    assert_eq!(served.session().list(&person).await.expect("listed").len(), open, "its own closed");
    runs(&bench, &client, ("session.attach", json!({ "session": theirs.0 }))).await;
    is_asked(&bench, &client, ("session.project.discard_and_close", json!({}))).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_asks_before_it_deletes_what_an_earlier_one_made() {
    let bench = on_files();
    let (person, served) = (CallContext::local(), bench.commands.clone().served());
    let (client, _host) = deleter(&bench).await;
    let run = script(&client, r#"session.new("scratch"); session.threads.comment([], "kept", []);"#).await;
    let (status, output) = ended(&client, &run).await;
    let open = served.session().list(&person).await.expect("listed");
    let made = open.iter().find(|session| session.name.as_str() == "scratch");
    let made = made.unwrap_or_else(|| panic!("none made: {status} {output}")).id;
    let text = format!("session.attach({}); session.project.discard_and_close();", made.0);
    named_script(&client, ("later", &text)).await;
    says_no(&bench, "session.project.discard_and_close").await;
    let left = served.session().list(&person).await.expect("listed");
    assert!(left.iter().any(|session| session.id == made), "it stays open");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_the_person_changed_is_not_the_agents_own_any_more() {
    let bench = on_files();
    let (person, served) = (CallContext::local(), bench.commands.clone().served());
    let theirs = served.session().list(&person).await.expect("listed").first().expect("one").id;
    let (client, _host) = deleter(&bench).await;
    let made = makes(&bench, &client).await;
    assert_ne!(made, theirs);
    served.session().attach(&person, made).await.expect("open");
    let tape = taped(&bench).await;
    is_asked(&bench, &client, ("session.tapes.remove", json!({ "tape": tape }))).await;
    is_asked(&bench, &client, ("session.project.discard_and_close", json!({}))).await;
    assert_eq!(served.session().tapes().list(&person).await.expect("listed").len(), 1, "the tape stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_on_the_connection_of_an_ended_one_has_not_made_its_project() {
    let bench = on_files();
    let (person, served) = (CallContext::local(), bench.commands.clone().served());
    let theirs = served.session().list(&person).await.expect("listed").first().expect("one").id;
    let (client, host) = deleter(&bench).await;
    let first = bench.commands.actors().connections();
    runs(&bench, &client, ("session.new", json!({ "name": "scratch" }))).await;
    let open = served.session().list(&person).await.expect("listed");
    let made = open.iter().find(|session| session.id != theirs).expect("made").id;
    client.cancel().await.expect("it ends");
    until("the agent leaves", || bench.actors() == 1).await;
    drop(host);

    let (client, _host) = deleter(&bench).await;
    assert_eq!(bench.commands.actors().connections(), first, "the numbers start again");
    runs(&bench, &client, ("session.attach", json!({ "session": made.0 }))).await;
    is_asked(&bench, &client, ("session.project.discard_and_close", json!({}))).await;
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
