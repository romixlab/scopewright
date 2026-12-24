//! What stays when a script, its project or the app ends (SCR-1): the marks of a run that did not start, what the person
//! typed, which calls are new, and the runs of a project that closes.

use crate::project::at;
use crate::scripts::{CYCLE, CYCLE_AND_UNDO, Lines, agent, person, refusal, text, with_scripts};
use crate::{Bench, WALL_ZERO};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api::Scopewright as _;
use sw_api_types::ActorId;
use sw_commands::{Limits, ScriptDraft};
use sw_script_api::{CheckReportOwned, ScriptId, ScriptRunOn, ScriptRunSpec, ScriptUse, Scripts as _, ScriptsError};
use sw_session_api::{Project as _, Session as _};
use sw_settings::ScriptsSettings;

/// A script whose run is held until the answer says otherwise.
fn held(bench: &Bench) -> Arc<Lines> {
    let language = Arc::new(Lines { is_held: AtomicBool::new(true), ..Lines::default() });
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    language
}

/// The person types `holds` into `script`, from the text it has now.
async fn types(bench: &Bench, script: ScriptId, holds: &str) {
    let draft = ScriptDraft { base: person(bench).get(script).await, text: holds.to_owned() };
    bench.commands.keep_script_draft(bench.commands.focused(), script, Arc::new(draft));
}

async fn is_unsaved(bench: &Bench) -> bool {
    bench.served.session().current(&Bench::person()).await.expect("the session").unsaved
}

/// The names and texts of the scripts.
async fn all(bench: &Bench) -> Vec<(String, String)> {
    let mut all = Vec::new();
    for info in person(bench).list().await {
        let read = person(bench).get(info.script).await;
        all.push((info.name.to_string(), read.text.to_string()));
    }
    all
}

#[tokio::test]
async fn a_run_that_does_not_start_leaves_what_an_agent_wrote_to_be_seen() {
    let bench = Bench::new();
    let language = held(&bench);
    let script = person(&bench).program("read a").await;
    let mut runs = Vec::new();
    // as many as run at once
    while let Ok(run) = person(&bench).run(script, true).await {
        runs.push(run);
        assert!(runs.len() < 100, "there is a limit");
    }
    let next = person(&bench).create("next", ScriptUse::Program, "read a").await;
    agent(&bench).edit(next, CYCLE).await;
    assert_eq!(refusal(person(&bench).run(next, true).await), ScriptsError::Runs, "no room");
    let report = person(&bench).check(next).await;
    let by: Vec<Option<ActorId>> = report.calls.iter().map(|call| call.changed_by).collect();
    assert_eq!((by, report.seen), (vec![Some(Bench::agent_id())], false), "nothing ran, so it is still to be seen");
    language.is_held.store(false, Ordering::Release);
    for run in runs {
        person(&bench).ended(run).await;
    }
}

#[tokio::test]
async fn a_typed_text_is_unsaved_work_that_a_save_writes_and_a_close_asks_about() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let bench = with_scripts(Bench::on_files());
    let script = person(&bench).program("read a").await;
    let session = bench.served.session();
    let project = session.project();
    project.save_as(&Bench::person(), at(&file)).await.expect("saved");
    assert!(!is_unsaved(&bench).await);
    types(&bench, script, "read b").await;
    assert!(is_unsaved(&bench).await, "it is typed, not saved");
    project.close(&Bench::person()).await.expect_err("the person is asked first");
    let served = Arc::clone(&bench.served);
    let save = tokio::spawn(async move { served.session().project().save(&Bench::agent()).await });
    bench.approve_next().await;
    save.await.expect("the task ends").expect("an agent saves the project");
    assert_eq!(
        person(&bench).get(script).await.text.as_str(),
        "read a",
        "a half-written text is the person's to save"
    );
    assert!(is_unsaved(&bench).await);
    project.save(&Bench::person()).await.expect("saved");
    assert_eq!(person(&bench).get(script).await.text.as_str(), "read b");
    assert!(!is_unsaved(&bench).await);
    let draft = bench
        .commands
        .script_draft(bench.commands.focused(), script)
        .expect("the tile takes from it what was saved");
    assert!(!draft.is_unsaved() && draft.base.info.revision == person(&bench).get(script).await.info.revision);
}

#[tokio::test]
async fn a_typed_text_whose_script_changed_or_went_is_saved_as_a_script_of_its_own() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let bench = with_scripts(Bench::on_files());
    let script = person(&bench).program("read a").await;
    let gone = person(&bench).create("scan", ScriptUse::Program, "read a").await;
    person(&bench).create("power, typed text", ScriptUse::Program, "read d").await;
    types(&bench, script, "read mine").await;
    types(&bench, gone, "read mine too").await;
    agent(&bench).edit(script, "read theirs").await;
    person(&bench).remove(gone).await.expect("removed");
    bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
    let expected = [
        ("power", "read theirs"),
        ("power, typed text", "read d"),
        ("power, typed text 2", "read mine"),
        ("scan, typed text", "read mine too"),
    ];
    assert_eq!(all(&bench).await, expected.map(|(name, text)| (name.to_owned(), text.to_owned())));
    assert!(!is_unsaved(&bench).await);
}

#[tokio::test]
async fn what_a_script_never_did_is_new_also_after_a_restart() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let bench = with_scripts(Bench::on_files());
    let script = person(&bench).program(CYCLE).await;
    let session = bench.served.session();
    let project = session.project();
    project.save_as(&Bench::person(), at(&file)).await.expect("saved");
    let new = |calls: &[sw_script_api::CommandCallOwned]| calls.iter().map(|call| call.is_new).collect::<Vec<_>>();
    assert_eq!(new(&person(&bench).check(script).await.calls), [false], "nothing to compare with");
    person(&bench).runs_through(script).await;
    person(&bench).edit(script, CYCLE_AND_UNDO).await;
    agent(&bench).runs_through(script).await;
    assert_eq!(new(&person(&bench).check(script).await.calls), [false, true], "an agent's run is not the person's");
    project.save(&Bench::person()).await.expect("saved");
    let Bench { root, commands, served, .. } = bench;
    // the project file is free once the app is gone
    drop((commands, served));

    let bench = with_scripts(Bench::on_files_again(root, [8; 16], WALL_ZERO, Limits::default()));
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    assert_eq!(new(&person(&bench).check(script).await.calls), [false, true], "it is known on this PC");
    person(&bench).runs_through(script).await;
    assert_eq!(new(&person(&bench).check(script).await.calls), [false, false]);
}

#[tokio::test]
async fn a_project_closes_once_its_script_ended_and_a_refused_close_stops_none() {
    let bench = Bench::new();
    let language = held(&bench);
    let script = person(&bench).program("read a").await;
    let run = person(&bench).run(script, true).await.expect("it starts");
    let session = bench.served.session();
    let project = session.project();
    project.close(&Bench::person()).await.expect_err("the script is not saved");
    assert_eq!(bench.commands.running_scripts(None).len(), 1, "it runs on");
    let status = person(&bench).0.served.scripts().status(&Bench::person(), run).await.expect("it is listed");
    assert!(status.ended.is_none());
    // the language ends at once when it is let go, as one that was told to stop does
    language.is_held.store(false, Ordering::Release);
    project.discard_and_close(&Bench::person()).await.expect("closed");
    assert!(bench.commands.running_scripts(None).is_empty());
    assert!(
        bench.served.scripts().runs(&Bench::person()).await.expect("listed").is_empty(),
        "its runs went with it"
    );
}

#[tokio::test]
async fn no_script_starts_while_the_app_quits() {
    let bench = Bench::new();
    let language = held(&bench);
    let script = person(&bench).program("read a").await;
    person(&bench).run(script, true).await.expect("it starts");
    let mut end = bench.commands.end_scripts();
    assert!(!end.is_over(), "one still runs");
    let CheckReportOwned { revision, list, .. } = person(&bench).check(script).await;
    let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: Some(list) };
    bench.served.scripts().run(&Bench::person(), spec).await.expect_err("the app quits");
    language.is_held.store(false, Ordering::Release);
    while !end.is_over() {
        tokio::task::yield_now().await;
    }
    assert!(bench.commands.running_scripts(None).is_empty());
    drop(end);
    person(&bench).runs_through(script).await;
}

#[tokio::test]
async fn only_the_person_says_that_something_may_stay_on() {
    let bench = with_scripts(Bench::new());
    let scripts = bench.served.scripts();
    scripts
        .leave_on(&Bench::agent(), text("devices.pw0.load.enable"))
        .await
        .expect_err("an agent may not");
    scripts
        .leave_on(&Bench::person(), text("devices.pw0.load.enable"))
        .await
        .expect("nothing is on: nothing to do");
}
