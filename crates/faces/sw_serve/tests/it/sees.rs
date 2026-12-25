//! What an agent of another PC sees of the app and may stop: every open project without its path, itself and its scripts.

use crate::reach::{ask, far, named_script, on_files, saved, within};
use crate::{Bench, connect, me};
use serde_json::{Value, json};
use sw_api::Scopewright as _;
use sw_api::sw_script_api::{NewScriptOwned, ScriptRunOn, ScriptRunSpec, ScriptUse, Scripts as _};
use sw_api::sw_session_api::Session as _;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// What a tool answered, as JSON.
fn json_of((_, text): &(bool, String)) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{error}: {text}"))
}

/// A script that runs until it is stopped.
const LASTING: &str = r#"for n in 0..100000 { sleep(q("20 ms")); }"#;

/// Starts the script `text` as the person of the app does, who saw its list.
async fn persons_script(bench: &Bench, text: &str) {
    let (served, cx) = (bench.commands.clone().served(), CallContext::local());
    let scripts = served.scripts();
    let spec = NewScriptOwned {
        name: MaxLen::new("the person's".to_owned()).expect("short"),
        used_as: ScriptUse::Program,
        text: MaxLen::new(text.to_owned()).expect("short"),
    };
    let script = scripts.create(&cx, spec).await.expect("made");
    let report = scripts.check(&cx, script).await.expect("checked");
    let run = ScriptRunSpec {
        script,
        revision: report.revision,
        on: ScriptRunOn::Session,
        seen: Some(report.list),
    };
    scripts.run(&cx, run).await.expect("it starts");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_of_another_pc_sees_every_open_project_and_no_path() {
    let bench = on_files();
    let projects = bench.folder.path().join("app").join("projects");
    std::fs::create_dir_all(&projects).expect("made");
    saved(&bench, &projects.join("bench.wwt")).await;
    let (client, host, _shown, _door) = far(&bench).await;
    let name = MaxLen::new("other project".to_owned()).expect("short");
    bench.commands.clone().served().session().new(&CallContext::local(), name).await.expect("made");
    let local = connect(&host).await;
    let count = |answer: &(bool, String)| json_of(answer).as_array().map_or(usize::MAX, Vec::len);
    for (path, here) in [("session.list", 2), ("session.recent", 1)] {
        let seen = ask(&local, "query", path, json!({})).await;
        assert_eq!(count(&seen), here, "{path} for an agent of this PC: {}", seen.1);
    }
    for (path, there) in [("session.list", 2), ("session.recent", 0), ("session.untitled", 0)] {
        let seen = ask(&client, "query", path, json!({})).await;
        assert_eq!(count(&seen), there, "{path}: {}", seen.1);
        assert!(!seen.1.contains(".wwt"), "{path}: {}", seen.1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_of_another_pc_sees_and_stops_itself_alone() {
    let bench = on_files();
    let (client, host, _shown, _door) = far(&bench).await;
    let local = connect(&host).await;
    let own = me(&client).await["Ok"]["id"].clone();
    let other = me(&local).await["Ok"]["id"].clone();
    let theirs = named_script(&local, ("theirs", LASTING)).await;
    let mine = named_script(&client, ("mine", LASTING)).await;
    persons_script(&bench, LASTING).await;

    let listed = ask(&client, "query", "actors.list", json!({})).await;
    let ids: Vec<Value> = json_of(&listed).as_array().expect("a list").iter().map(|actor| actor["id"].clone()).collect();
    assert!(ids.contains(&own) && !ids.contains(&other) && ids.len() == 2, "itself and its script: {}", listed.1);
    let runs = ask(&client, "query", "scripts.runs", json!({})).await;
    let runs = json_of(&runs)["Ok"].as_array().expect("a list").clone();
    assert_eq!(runs.iter().map(|run| &run["run"]).collect::<Vec<_>>(), [&mine]);

    for (path, args, why) in [
        ("actors.stop", json!({ "actor": other }), "UnknownActor"),
        ("scripts.stop", json!({ "run": theirs }), "UnknownRun"),
        ("scripts.pause", json!({ "run": theirs, "paused": true }), "UnknownRun"),
    ] {
        let answer = ask(&client, "execute", path, args).await;
        assert!(answer.1.contains(why), "{path}: {}", answer.1);
    }
    let all = ask(&client, "execute", "actors.stop", json!({ "actor": null })).await;
    assert!(!all.0, "{}", all.1);
    let listed = json_of(&ask(&local, "query", "actors.list", json!({})).await);
    let is_stopped = |id: &Value| listed.as_array()?.iter().find(|actor| actor["id"] == *id)?["stopped"].as_bool();
    assert_eq!((is_stopped(&own), is_stopped(&other)), (Some(true), Some(false)), "{listed}");

    let served = bench.commands.clone().served();
    for run in served.scripts().runs(&CallContext::local()).await.expect("listed").iter() {
        served.scripts().stop(&CallContext::local(), run.run).await.expect("the person stops any");
    }
    within("both end", async || {
        let runs = served.scripts().runs(&CallContext::local()).await.expect("listed");
        runs.iter().all(|run| run.ended.is_some())
    })
    .await;
}
