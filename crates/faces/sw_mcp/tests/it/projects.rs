//! Each call names the open project it is for, or goes to its caller's default; the answer says which it was (AI-25, AI-27).

use crate::guide::{SoundFolder, example_bench};
use crate::{Agent, Bench, NOTES_MAX, PIPE_BYTES, params, text, texts};
use rmcp::ServiceExt as _;
use serde_json::{Value, json};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_api::sw_view_api::View as _;
use sw_api_types::SessionId;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The person makes a project called `name`, which comes to the front.
async fn made(bench: &Bench, name: &str) -> u32 {
    let name = MaxLen::new(name.to_owned()).expect("short");
    bench.served.session().new(&CallContext::local(), name).await.expect("room for one more").0
}

/// The person closes project `id`.
async fn close(bench: &Bench, id: u32) {
    let (session, person) = (bench.served.session(), CallContext::local());
    session.attach(&person, SessionId(id)).await.expect("open");
    session.project().discard_and_close(&person).await.expect("closed");
}

/// A mark called `name`, in `project` if one is given.
fn mark(name: &str, project: Option<u32>) -> Value {
    let args = json!({ "target": { "Time": "1 s" }, "name": name, "kind": "Note" });
    json!({ "path": "view.mark", "args": args, "project": project })
}

/// The number of the project in front, with a mark: an empty one closes as the person leaves it.
async fn kept(bench: &Bench) -> u32 {
    bench.ok("execute", mark("first", None)).await;
    bench.commands.focused().0
}

/// The names of the marks in `project`.
async fn marks(bench: &Bench, project: u32) -> String {
    let args = json!({ "after": null, "limit": 10 });
    bench
        .ok("query", json!({ "path": "session.threads.user_items", "args": args, "project": project }))
        .await
        .to_string()
}

#[tokio::test(start_paused = true)]
async fn one_batch_works_in_three_of_eight_open_projects() {
    let bench = Bench::new().await;
    let first = bench.commands.focused().0;
    bench.ok("execute", mark("m1", None)).await;
    let mut projects = vec![first];
    for nth in 2..=8 {
        projects.push(made(&bench, &format!("bench {nth}")).await);
        // an empty one closes as the person leaves it
        bench.ok("execute", mark(&format!("m{nth}"), projects.last().copied())).await;
    }
    let [third, eighth] = [projects[2], projects[7]];
    let calls = [
        mark("a", Some(third)),
        mark("b", None),
        mark("c", Some(eighth)),
        mark("d", Some(third)),
    ];
    let answer = bench.ok("batch", json!({ "calls": calls })).await;
    assert_eq!(answer["projects"], json!([third, first, eighth, third]), "{answer}");
    let has = async |project, name: &str| marks(&bench, project).await.contains(&format!("\"{name}\""));
    for (project, names) in [(third, ["a", "d"]), (first, ["b", "m1"]), (eighth, ["c", "m8"])] {
        for name in names {
            assert!(has(project, name).await, "{name} in {project}");
        }
    }
    assert!(!has(first, "a").await && !has(third, "b").await && !has(projects[1], "c").await);

    let all = bench
        .ok("batch", json!({ "calls": [mark("e", None), mark("f", Some(first))], "project": eighth }))
        .await;
    assert_eq!(all["projects"], json!([eighth, first]), "the batch names it for the calls that do not");
}

#[tokio::test(start_paused = true)]
async fn a_batch_goes_on_in_the_project_it_attached_to() {
    let bench = Bench::new().await;
    let first = kept(&bench).await;
    let second = made(&bench, "second").await;
    let attach = json!({ "path": "session.attach", "args": { "session": second } });
    let answer = bench.ok("batch", json!({ "calls": [mark("a", None), attach, mark("b", None)] })).await;
    assert_eq!(answer["projects"], json!([first, first, second]), "{answer}");
}

#[tokio::test(start_paused = true)]
async fn an_answer_names_its_project_and_the_first_one_all_that_are_open() {
    let bench = Bench::new().await;
    let first = bench.commands.focused().0;
    let kept = MaxLen::new("kept".to_owned()).expect("short");
    let at = sw_api_types::SessionTime::new(ww_si::Nanos::new(5));
    let target = sw_api_types::TargetOwned::Time(at);
    bench
        .served
        .view()
        .mark(&CallContext::local(), target, kept, sw_api_types::MarkerKind::Note)
        .await
        .expect("it holds something");
    let second = made(&bench, "second").await;
    let current = json!({ "path": "session.current" });
    let answer = bench.call("query", current.clone()).await;
    let said = texts(&answer).last().copied().expect("a text").to_owned();
    assert!(
        said.starts_with(&format!("Project of this call: {first} ")),
        "the one in front as it started: {said}"
    );
    assert!(said.contains(&format!("{second} \"second\" (in front)")) && said.contains("`project`"), "{said}");
    let later = bench.call("query", json!({ "path": "session.current", "project": second })).await;
    assert_eq!(texts(&later).last().copied(), Some(format!("Project of this call: {second} \"second\".").as_str()));
}

#[tokio::test(start_paused = true)]
async fn a_call_without_a_project_runs_nowhere_once_the_default_closed() {
    let bench = Bench::new().await;
    let first = kept(&bench).await;
    let second = made(&bench, "second").await;
    bench.ok("execute", mark("kept", Some(second))).await;
    close(&bench, first).await;
    assert_eq!(bench.commands.focused().0, second, "a single one is left");
    for (tool, call) in [("execute", mark("lost", None)), ("query", json!({ "path": "session.current" }))] {
        let refused = bench.error(tool, call).await;
        assert!(refused.contains(&format!("{second} \"second\"")) && refused.contains("`project`"), "{refused}");
    }
    let closed = bench.error("execute", mark("lost", Some(first))).await;
    assert!(closed.contains("not open") && closed.contains("\"second\""), "{closed}");
    assert!(!marks(&bench, second).await.contains("lost"));
    bench.ok("query", json!({ "path": "session.list" })).await;
    bench.ok("execute", mark("named", Some(second))).await;
    bench.ok("execute", json!({ "path": "session.attach", "args": { "session": second } })).await;
    bench.ok("execute", mark("default", None)).await;
}

#[tokio::test(start_paused = true)]
async fn a_project_that_is_no_number_is_refused_and_never_the_default() {
    let bench = Bench::new().await;
    let wrong = json!({ "path": "view.mark", "args": mark("x", None)["args"], "project": "second" });
    let refused = bench.error("execute", wrong).await;
    assert!(refused.contains("session.list"), "{refused}");
    assert!(!marks(&bench, bench.commands.focused().0).await.contains("\"x\""));
    let batch = bench.call("batch", json!({ "calls": [mark("x", None)], "projects": 1 })).await;
    assert_eq!(batch.is_error, Some(true), "a misspelt name is no silent default: {}", text(&batch));
}

#[tokio::test(start_paused = true)]
async fn two_agents_work_in_two_projects_at_once() {
    let bench = Bench::new().await;
    let first = kept(&bench).await;
    let second = made(&bench, "second").await;
    let (server_io, client_io) = tokio::io::duplex(PIPE_BYTES);
    let face = bench.mcp.clone();
    let face = tokio::spawn(async move { face.serve(server_io).await });
    let (notes, _kept) = tokio::sync::mpsc::channel(NOTES_MAX);
    let other = Agent { notes }.serve(client_io).await.expect("the second agent joins");
    for nth in 0..4 {
        let (a, b) = (mark(&format!("a{nth}"), None), mark(&format!("b{nth}"), None));
        let (one, two) = tokio::join!(bench.call("execute", a), other.peer().call_tool(params("execute", b)));
        let two = two.expect("the tool answers");
        assert!(one.is_error != Some(true) && two.is_error != Some(true), "{} {}", text(&one), text(&two));
    }
    let (in_first, in_second) = (marks(&bench, first).await, marks(&bench, second).await);
    for nth in 0..4 {
        let (a, b) = (format!("\"a{nth}\""), format!("\"b{nth}\""));
        assert!(
            in_first.contains(&a) && !in_first.contains(&b),
            "each in the one in front as it started: {in_first}"
        );
        assert!(in_second.contains(&b) && !in_second.contains(&a), "{in_second}");
    }
    other.cancel().await.expect("it leaves");
    face.await.expect("no panic").expect("a good end");
}

#[tokio::test(start_paused = true)]
async fn an_agent_saves_under_the_path_it_is_told_as_it_is() {
    let folder = SoundFolder::new("projects-suggested");
    let bench = example_bench(&folder).await;
    let suggested = bench.ok("query", json!({ "path": "session.project.suggest_path" })).await;
    let path = &suggested["Ok"];
    assert!(path.as_str().is_some_and(|path| path.ends_with(".wwt")), "{suggested}");
    let save = json!({ "path": "session.project.save_as", "args": { "path": path } });
    let saved = bench.ok("execute", save).await;
    assert!(saved["Err"].is_null(), "{saved}");
    let file = folder.0.join("app").join("projects").join(path.as_str().expect("a path"));
    assert!(file.is_file(), "in the projects folder: {}", file.display());
}
