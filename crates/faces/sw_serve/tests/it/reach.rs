//! How far an agent of another PC reaches in the app, over loopback.

use crate::outside::{bridged, opened, seated};
use crate::{Bench, Client, call, connect, me, open, until};
use serde_json::{Value, json};
use std::sync::Arc;
use sw_agent::Shown;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{AnswerOwned, DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned};
use sw_api::sw_script_api::Scripts as _;
use sw_api::sw_session_api::Session as _;
use sw_script_rhai::Rhai;
use sw_serve::McpHost;
use sw_settings::ScriptsSettings;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The answer of tool `tool` for `path` with `args`, as text, and whether it is an error. The answer is the first block;
/// one after it says that the texts are data (AI-31).
pub(crate) async fn ask(client: &Client, tool: &'static str, path: &str, args: Value) -> (bool, String) {
    let params = call(tool, json!({ "path": path, "args": args }));
    let result = client.peer().call_tool(params).await.expect("it answers");
    let text = result.content.first().and_then(|block| block.as_text()).expect("a text").text.clone();
    (result.is_error == Some(true), text)
}

/// An agent of another PC in tile 4.
pub(crate) async fn far(bench: &Bench) -> (Client, McpHost, Shown, sw_agent::Opened) {
    bench.commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    let host = bench.host();
    let shown = seated(bench, 4, Some("build"));
    let door = opened(bench);
    let (stdio, _) = bridged(door.address, 4);
    (open(stdio).await, host, shown, door)
}

/// Makes and starts the script `text`; its answer to the run.
pub(crate) async fn script(client: &Client, text: &str) -> Value {
    named_script(client, ("s", text)).await
}

/// [script] under the name `name`, which no other script of the project has.
pub(crate) async fn named_script(client: &Client, (name, text): (&str, &str)) -> Value {
    let made = ask(
        client,
        "execute",
        "scripts.create",
        json!({ "script": { "name": name, "used_as": "Program", "text": text } }),
    )
    .await;
    assert!(!made.0, "{}", made.1);
    let id = serde_json::from_str::<Value>(&made.1).expect("JSON")["Ok"].clone();
    let got = ask(client, "query", "scripts.get", json!({ "script": id })).await;
    let revision = serde_json::from_str::<Value>(&got.1).expect("JSON")["Ok"]["info"]["revision"].clone();
    let spec = json!({ "script": id, "revision": revision, "on": "Session", "seen": null });
    let run = ask(client, "execute", "scripts.run", json!({ "spec": spec })).await;
    assert!(!run.0, "{}", run.1);
    serde_json::from_str::<Value>(&run.1).expect("JSON")["Ok"].clone()
}

/// Waits for the end of `run`; how it went and what it printed.
pub(crate) async fn ended(client: &Client, run: &Value) -> (String, String) {
    let mut status = String::new();
    for _ in 0..500 {
        status = ask(client, "query", "scripts.status", json!({ "run": run })).await.1;
        if !status.contains("\"ended\":null") {
            break;
        }
        tokio::time::sleep(core::time::Duration::from_millis(10)).await;
    }
    assert!(!status.contains("\"ended\":null"), "it still runs: {status}");
    let output = ask(client, "query", "scripts.output", json!({ "run": run, "from": 0, "limit": 100 })).await.1;
    (status, output)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_of_another_pc_and_its_script_work_in_every_open_project() {
    let bench = on_files();
    saved(&bench, &bench.folder.path().join("first.wwt")).await;
    let (client, _host, _shown, _door) = far(&bench).await;
    let person = CallContext::local();
    let served = bench.commands.clone().served();
    let first = bench.commands.focused();
    let name = MaxLen::new("other project".to_owned()).expect("short");
    let other = served.session().new(&person, name).await.expect("made");
    let text: MaxLen<String, _> = MaxLen::new("words of the other".to_owned()).expect("short");
    {
        use sw_api::sw_session_api::Threads as _;
        served
            .session()
            .threads()
            .comment(&person, MaxLen::default(), text, MaxLen::default())
            .await
            .expect("said");
    }
    let listed = ask(&client, "query", "session.list", json!({})).await.1;
    assert!(listed.contains("\"first\"") && listed.contains("other project"), "both by name: {listed}");
    assert!(listed.contains("first.wwt"), "and by path, as an agent of this PC: {listed}");

    let run = script(&client, &format!("session.attach({}); print(session.threads.user_items((), 10));", other.0)).await;
    let (seen, output) = ended(&client, &run).await;
    assert!(output.contains("words of the other"), "{output}\n{seen}");
    let current = ask(&client, "query", "session.current", json!({})).await.1;
    assert!(
        current.contains(&format!("\"id\":{}", first.0)),
        "the script moved its own default alone: {current}"
    );
    let direct = ask(&client, "execute", "session.attach", json!({ "session": other.0 })).await;
    assert!(!direct.0 && bench.waiting() == 0, "unasked: {}", direct.1);
}

/// Waits until `is_so`, which asks the app, at most 20 s.
pub(crate) async fn within(what: &str, is_so: impl AsyncFn() -> bool) {
    let wait = async {
        while !is_so().await {
            tokio::time::sleep(core::time::Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(core::time::Duration::from_secs(20), wait)
        .await
        .unwrap_or_else(|_| panic!("never: {what}"));
}

/// Waits for a call held for the person, and lets it run once.
pub(crate) async fn says_yes(bench: &Bench) {
    until("the call waits for the person", || bench.waiting() == 1).await;
    let actors = bench.commands.actors();
    let waiting = actors.approvals(ApprovalFilter { actor: None, pending: true }, bench.commands.now());
    let id = waiting.first().expect("one waits").id;
    actors
        .answer(sw_actors::Connection::LOCAL, id, AnswerOwned::Once, bench.commands.now())
        .expect("answered");
}

/// A bench whose projects are files, as in the installed app.
pub(crate) fn on_files() -> Bench {
    on_folder(tempfile::tempdir().expect("a scratch folder"))
}

/// The same with the folders `folder` holds, as after a restart.
pub(crate) fn on_folder(folder: tempfile::TempDir) -> Bench {
    let clock = Arc::new(sw_session_host::SystemClock::new());
    let now = sw_session_host::Clock::now(&*clock);
    let actors = sw_actors::Actors::new("person", sw_actors::Settings::default(), now).expect("the person joins");
    let folders = sw_paths::Folders::under(folder.path().join("app"));
    let limits = sw_commands::Limits::default();
    let commands = sw_commands::Commands::on_files(Arc::new(actors), clock, Arc::new(sw_session_host::Threads), folders, [7; 16], limits);
    let device = Arc::new(sw_fake_device::FakePortwright::new());
    let commands = commands.expect("an untitled project");
    commands.use_importer(sw_data::import::Importer::in_place());
    commands.answer_disk_left(ww_si::Count::new(u64::MAX));
    Bench { commands, device, folder }
}

/// Saves the project in the person's window to `file`.
pub(crate) async fn saved(bench: &Bench, file: &std::path::Path) {
    use sw_api::sw_session_api::Project as _;
    let path: MaxLen<String, _> = MaxLen::new(file.to_str().expect("UTF-8").to_owned()).expect("short");
    let served = bench.commands.clone().served();
    served
        .session()
        .project()
        .save_as(&CallContext::local(), sw_api::sw_session_api::ProjectPathOwned(path))
        .await
        .expect("saved");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_of_a_tiles_agent_opens_no_project_file_elsewhere_unless_the_setting_lets_it() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("private.wwt");
    {
        let theirs = on_files();
        let served = theirs.commands.clone().served();
        let text: MaxLen<String, _> = MaxLen::new("private words".to_owned()).expect("short");
        {
            use sw_api::sw_session_api::Threads as _;
            served
                .session()
                .threads()
                .comment(&CallContext::local(), MaxLen::default(), text, MaxLen::default())
                .await
                .expect("said");
        }
        saved(&theirs, &file).await;
    }
    let bench = on_files();
    bench.commands.actors().set_reach(sw_actors::Reach { read_anywhere: false, write_anywhere: false });
    let (client, _host, _shown, _door) = far(&bench).await;
    let path = json!({ "path": file.to_str() });
    let direct = ask(&client, "execute", "session.open", path).await;
    let text = format!(
        "session.attach(session.open({:?})); print(session.threads.user_items((), 10));",
        file.to_str().expect("UTF-8")
    );
    let run = script(&client, &text).await;
    let (status, output) = ended(&client, &run).await;
    assert!(direct.1.contains("PathRefused"), "{direct:?}");
    assert!(!output.contains("private words"), "direct {direct:?}\n{output}\n{status}");

    bench.commands.actors().set_reach(sw_actors::Reach { read_anywhere: true, write_anywhere: false });
    let run = named_script(&client, ("again", &text)).await;
    says_yes(&bench).await;
    let (status, output) = ended(&client, &run).await;
    assert!(output.contains("private words"), "{output}\n{status}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_of_another_pc_opens_a_file_elsewhere_where_the_setting_and_the_person_let_it() {
    let bench = on_files();
    bench.commands.actors().set_reach(sw_actors::Reach { read_anywhere: false, write_anywhere: false });
    let (client, _host, _shown, _door) = far(&bench).await;
    let (there, missing) = (bench.folder.path().join("voice.wav"), bench.folder.path().join("none.wav"));
    sw_sound_testkit::Clip { rate: 48_000, bytes: 2 }.wav(&there, &[1, 2, 3, 4]).expect("written");
    let track = json!({ "run": { "record": vec![1; 16], "nonce": "1" }, "track": 1 });
    let calls = |path: &std::path::Path| {
        let path = path.to_str().expect("UTF-8").to_owned();
        [
            ("execute", "session.tapes.open_sound", json!({ "path": path, "start": null, "own_tape": false })),
            ("execute", "session.tapes.open_file", json!({ "path": path, "at": null, "spill": "Later" })),
            (
                "execute",
                "session.tapes.open_file_onto",
                json!({ "path": path, "track": track, "start": "Append", "spill": "Later" }),
            ),
            ("query", "session.tapes.file_time", json!({ "path": path })),
            ("query", "session.tapes.onto_tracks", json!({ "path": path })),
        ]
    };
    for ((tool, path, args), (_, _, none)) in calls(&there).into_iter().zip(calls(&missing)) {
        let (is_error, text) = ask(&client, tool, path, args).await;
        assert!(text.contains("PathRefused"), "{path}: {text}");
        assert_eq!(ask(&client, tool, path, none).await, (is_error, text), "{path}: a missing file has the same answer");
    }
    // Persist, which the policy asks about.
    let import = json!({ "path": there.to_str() });
    let ((_, text), ()) = tokio::join!(ask(&client, "execute", "layouts.import", import), says_yes(&bench));
    assert!(text.contains("PathRefused"), "layouts.import: {text}");

    bench.commands.actors().set_reach(sw_actors::Reach { read_anywhere: true, write_anywhere: false });
    for (tool, path, args) in calls(&there) {
        let ((_, text), ()) = tokio::join!(ask(&client, tool, path, args), says_yes(&bench));
        assert!(!text.contains("PathRefused"), "{path}: {text}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_of_another_pc_opens_and_compares_projects_unasked() {
    let bench = on_files();
    let (client, _host, _shown, _door) = far(&bench).await;
    let folder = bench.folder.path().join("app").join("projects");
    std::fs::create_dir_all(&folder).expect("made");
    saved(&bench, &folder.join("bench.wwt")).await;
    let own = bench.commands.focused();
    let other = MaxLen::new("other project".to_owned()).expect("short");
    let other = bench.commands.clone().served().session().new(&CallContext::local(), other).await.expect("made");
    let compares = json!({ "sessions": [own.0, other.0], "alignment": "Wall" });
    let as_a_file = json!({ "path": "bench.wwt", "at": null, "spill": "Later" });
    for call in [
        ("session.open", json!({ "path": "bench.wwt" })),
        ("session.tapes.open_file", as_a_file),
        ("session.compare", compares),
    ] {
        crate::asks::runs(&bench, &client, call).await;
    }
    let tab = ask(&client, "execute", "session.tab", json!({ "session": other.0 })).await;
    assert!(tab.0, "a tab on another project: {}", tab.1);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_agent_was_granted_ends_with_its_program() {
    for keeps_a_tab in [false, true] {
        let bench = Bench::new();
        let (client, _host, shown, _door) = far(&bench).await;
        let id = serde_json::from_value::<Value>(me(&client).await).expect("JSON")["Ok"]["id"].clone();
        let agent = bench
            .commands
            .actors()
            .list()
            .into_iter()
            .find(|actor| json!(actor.id.0) == id || actor.name.as_str().contains("build"));
        let spec = GrantSpecOwned {
            actor: agent.expect("it is there").id,
            device: DeviceMatchOwned::Any,
            effects: Effects::ACTUATE,
            ends: GrantEnd::SessionEnd,
        };
        let now = sw_session_host::Clock::now(&sw_session_host::SystemClock::new());
        bench
            .commands
            .actors()
            .grant(sw_actors::Connection::LOCAL, (spec, bench.in_front()), now)
            .expect("granted");
        if keeps_a_tab {
            let own = bench.commands.focused();
            let tab = ask(&client, "execute", "session.tab", json!({ "session": own.0 })).await;
            assert!(!tab.0, "{}", tab.1);
        }
        drop(shown);
        until("the bridge ends", || client.is_closed() || client.peer().is_transport_closed()).await;
        until("the agent and its grant are gone", || {
            (bench.actors(), bench.commands.actors().grants(now).len()) == (1, 0)
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_of_an_agent_stops_acting_with_its_program() {
    for keeps_a_tab in [false, true] {
        let bench = Bench::new();
        let (client, _host, shown, _door) = far(&bench).await;
        if keeps_a_tab {
            let own = bench.commands.focused();
            let tab = ask(&client, "execute", "session.tab", json!({ "session": own.0 })).await;
            assert!(!tab.0, "{}", tab.1);
        }
        let text = r#"for n in 0..2000 { session.threads.comment([], "still here", []); sleep(q("20 ms")); }"#;
        let _run = script(&client, text).await;
        let person = CallContext::local();
        let served = bench.commands.clone().served();
        let count = async || {
            use sw_api::sw_session_api::Threads as _;
            let page = served.session().threads().user_items(&person, None, 1000).await.expect("readable");
            page.items.len()
        };
        within("the script acts", async || count().await > 0).await;
        drop(shown);
        until("the bridge ends", || client.is_closed() || client.peer().is_transport_closed()).await;
        within("its script ends", async || {
            let runs = served.scripts().runs(&person).await.expect("listed");
            runs.iter().all(|run| run.ended.is_some())
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn one_agent_of_another_pc_leaves_room_for_those_of_this_one() {
    let bench = Bench::new();
    let (_first, host, _shown, door) = far(&bench).await;
    let mut held = Vec::new();
    for _ in 0..40 {
        let (stdio, ended) = bridged(door.address, 4);
        let session = tokio::time::timeout(core::time::Duration::from_secs(2), async {
            use rmcp::ServiceExt as _;
            let (read, write) = tokio::io::split(stdio);
            crate::Agent.serve((read, write)).await
        });
        match session.await {
            Ok(Ok(client)) => held.push((client, ended)),
            _ => break,
        }
    }
    let local = tokio::time::timeout(core::time::Duration::from_secs(3), async { me(&connect(&host).await).await }).await;
    assert!(local.is_ok(), "no room for an agent of this PC after {} sessions", held.len() + 1);
}

/// Whether a file at `at`, or in the folder `at`, has the bytes of `text`.
pub(crate) fn holds(at: &std::path::Path, text: &str) -> bool {
    if at.is_dir() {
        let mut inside = std::fs::read_dir(at).expect("a folder");
        return inside.any(|entry| holds(&entry.expect("an entry").path(), text));
    }
    std::fs::read(at).is_ok_and(|bytes| bytes.windows(text.len()).any(|part| part == text.as_bytes()))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_project_names_no_other_pc() {
    let bench = on_files();
    let (client, _host, _shown, _door) = far(&bench).await;
    let said = ask(
        &client,
        "execute",
        "session.threads.comment",
        json!({ "targets": [], "text": "hello there", "tags": [] }),
    )
    .await;
    assert!(!said.0, "{}", said.1);
    let folder = bench.folder.path().join("saved");
    std::fs::create_dir(&folder).expect("made");
    saved(&bench, &folder.join("shared.wwt")).await;
    assert!(holds(&folder, "hello there"), "the text is readable in the file");
    assert!(!holds(&folder, "Claude@build"), "the file names the other PC");
    let me = me(&client).await.to_string();
    assert!(me.contains("Claude@build"), "the app shows it: {me}");
}
