//! Projects through the gate (PLAT-8): saved under a name and opened again, closed, and an agent's paths as far as
//! the settings `agents.*` reach (AI-9).

use crate::Bench;
use crate::session::{cycle, name, refused};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_commands::{SESSION, UNTITLED};
use sw_session_api::{DiskLeftOwned, PROJECT_PATH_MAX, Project as _, ProjectPathOwned, Session as _, SessionError, Tapes as _};
use sw_settings::AgentsSettings;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// `path` as a project path.
pub(crate) fn path(path: &str) -> ProjectPathOwned {
    ProjectPathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(path.to_owned()).expect("a short path"))
}

/// `file` as a project path.
pub(crate) fn at(file: &Path) -> ProjectPathOwned {
    path(file.to_str().expect("a scratch path is text"))
}

/// The scratch projects of untitled sessions under the bench's root: their files, and folders of pieces.
pub(crate) fn scratch(bench: &Bench) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(bench.root.path().join("untitled")) else {
        return Vec::new();
    };
    let paths = entries.map(|entry| entry.expect("a folder entry").path());
    paths.filter(|path| !path.extension().is_some_and(|ext| ext == "files")).collect()
}

/// Whether `reply` is refused for the session's state.
pub(crate) fn wrong_state<T: std::fmt::Debug>(reply: &Result<T, CallError<SessionError>>) -> bool {
    matches!(reply, Err(CallError::Common(_)))
}

#[tokio::test(start_paused = true)]
async fn a_project_saved_under_a_name_opens_again_with_its_tapes() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    let tape = cycle(&bench).await;
    session.tapes().rename(&cx, tape.tape, name("plug test")).await.expect("a tape of the session");
    assert!(scratch(&bench).is_empty(), "the untitled project lies in RAM");
    let file = kept.path().join("bench.wwt");
    session.project().save_as(&cx, at(&file)).await.expect("saved");
    let current = session.current(&cx).await.expect("the one session");
    assert_eq!((current.name.as_str(), current.path, current.unsaved), ("bench", Some(at(&file)), false));
    assert!(scratch(&bench).is_empty(), "the untitled project's folder is gone");

    let next = cycle(&bench).await;
    assert_eq!(next.tape, tape.tape, "the next act joins tape 1");
    assert_ne!(next.run, tape.run, "on a run of its own: the save closed the first");
    assert!(session.current(&cx).await.expect("the one session").unsaved);
    session.project().save(&cx).await.expect("saved again");
    drop(bench);

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let tapes = session.tapes().list(&cx).await.expect("readable");
    let names: Vec<_> = tapes.iter().map(|tape| (tape.name.as_str(), tape.end.is_some(), tape.runs.len())).collect();
    assert_eq!(names, [("plug test", true, 2)], "one tape of both runs");
    assert_eq!(bench.acts().await.len(), 2, "the acts read from the project");
    assert!(scratch(&bench).is_empty(), "the untitled project made at the start is gone");
}

#[tokio::test(start_paused = true)]
async fn unsaved_changes_hold_a_close_until_discarded() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    let other = bench.root.path().join("other.wwt");
    session.project().save_as(&cx, at(&other)).await.expect("an empty project saves");
    session.project().close(&cx).await.expect("nothing to save");
    cycle(&bench).await;
    assert!(wrong_state(&session.project().close(&cx).await), "a close waits for a save");
    session.project().discard_and_close(&cx).await.expect("discarded");
    let current = session.current(&cx).await.expect("the one session");
    assert_eq!((current.id, current.name.as_str(), current.path, current.unsaved), (SESSION, UNTITLED, None, false));
    assert!(session.tapes().list(&cx).await.expect("readable").is_empty());
    assert!(scratch(&bench).is_empty(), "a new untitled project in RAM");
    session.open(&cx, at(&other)).await.expect("nothing to save");
    assert!(scratch(&bench).is_empty(), "the empty untitled session is gone");
    assert_eq!(session.list(&cx).await.expect("readable").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_project_opens_beside_a_session_with_unsaved_changes() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    let other = bench.root.path().join("other.wwt");
    session.project().save_as(&cx, at(&other)).await.expect("an empty project saves");
    session.project().close(&cx).await.expect("nothing to save");
    cycle(&bench).await;
    let opened = session.open(&cx, at(&other)).await.expect("in a session of its own");
    assert_ne!(opened, SESSION);
    let list = session.list(&cx).await.expect("readable");
    let unsaved: Vec<_> = list.iter().map(|info| (info.id, info.unsaved)).collect();
    assert_eq!(unsaved, [(SESSION, true), (opened, false)], "the first keeps its changes");
    assert_eq!(
        session.open(&cx, at(&other)).await.expect("open already"),
        opened,
        "a project open already is attached to"
    );

    session.attach(&cx, SESSION).await.expect("an open session");
    assert!(wrong_state(&session.project().close(&cx).await), "a close waits for a save");
    session.project().discard_and_close(&cx).await.expect("discarded");
    let current = session.current(&cx).await.expect("the session left");
    assert_eq!((current.id, current.path, current.unsaved), (opened, Some(at(&other)), false));
    assert!(scratch(&bench).is_empty(), "the discarded untitled project's folder is gone");
    assert_eq!(session.list(&cx).await.expect("readable").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_save_needs_a_name_and_a_new_file() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    assert!(wrong_state(&session.project().save(&cx).await), "an untitled project is saved with save_as");
    let taken = bench.root.path().join("taken.wwt");
    std::fs::write(&taken, b"not a project").expect("written");
    assert_eq!(refused(session.project().save_as(&cx, at(&taken)).await), Some(SessionError::Exists));
    assert_eq!(refused(session.open(&cx, at(&taken)).await), Some(SessionError::NotAProject));
    let missing = bench.root.path().join("missing");
    assert_eq!(refused(session.open(&cx, at(&missing)).await), Some(SessionError::NotFound));
}

/// The agent's `session.project.save_as(to)`, which the person approves.
async fn agent_saves_as(bench: &Bench, to: &str) -> Result<(), CallError<SessionError>> {
    let served = Arc::clone(&bench.served);
    let to = path(to);
    let call = tokio::spawn(async move { served.session().project().save_as(&Bench::agent(), to).await });
    bench.approve_next().await;
    call.await.expect("the task ends")
}

/// Lets agents read anywhere while `read_anywhere`, and write anywhere while `write_anywhere`.
pub(crate) fn reach(bench: &Bench, (read_anywhere, write_anywhere): (bool, bool)) {
    bench
        .commands
        .use_agents_settings(AgentsSettings { read_anywhere, write_anywhere, ..AgentsSettings::default() });
}

#[tokio::test(start_paused = true)]
async fn an_agent_saves_a_project_only_in_the_projects_folder_by_default() {
    let bench = Bench::on_files();
    agent_saves_as(&bench, "run-1").await.expect("saved");
    let file = bench.root.path().join("projects").join("run-1.wwt");
    assert!(file.is_file(), "the agent's name, in the projects folder, with the extension");

    let outside = bench.root.path().join("run-2.wwt");
    std::fs::create_dir_all(bench.root.path().join("elsewhere")).expect("a folder");
    #[cfg(unix)]
    std::os::unix::fs::symlink(bench.root.path().join("elsewhere"), bench.root.path().join("projects/link")).expect("a link");
    let absolute = outside.to_str().expect("a scratch path is text");
    for out in [absolute, "../run-2", "../untitled/run-2", "link/run-2"] {
        assert_eq!(refused(agent_saves_as(&bench, out).await), Some(SessionError::PathRefused), "{out}");
    }
    assert!(!outside.exists(), "nothing written outside the projects folder");
    assert!(!bench.root.path().join("elsewhere/run-2.wwt").exists(), "nothing written through the link");
}

#[tokio::test(start_paused = true)]
async fn an_agent_saves_a_project_anywhere_with_write_anywhere() {
    let bench = Bench::on_files();
    reach(&bench, (false, true));
    let outside = bench.root.path().join("run-2.wwt");
    agent_saves_as(&bench, outside.to_str().expect("a scratch path is text"))
        .await
        .expect("a write anywhere");
    assert!(outside.is_file(), "the agent's absolute path, as given");
    agent_saves_as(&bench, "../run-3").await.expect("a write anywhere");
    assert!(bench.root.path().join("run-3.wwt").is_file(), "relative to the projects folder");
    let untitled = refused(agent_saves_as(&bench, "../untitled/run-4").await);
    assert_eq!(untitled, Some(SessionError::PathRefused), "the untitled folder stays out of reach");
}

#[tokio::test(start_paused = true)]
async fn an_agent_opens_a_project_anywhere_by_default() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let (cx, agent) = (Bench::person(), Bench::agent());
    session.project().spill(&cx).await.expect("spilled");
    let spilled = scratch(&bench);
    let [live] = spilled.as_slice() else {
        panic!("one untitled project on disk: {spilled:?}")
    };
    assert_eq!(
        refused(session.open(&agent, at(live)).await),
        Some(SessionError::PathRefused),
        "a live session's store"
    );

    let outside = bench.root.path().join("elsewhere.wwt");
    session.project().save_as(&cx, at(&outside)).await.expect("a person's path");
    session.open(&agent, at(&outside)).await.expect("a read anywhere");
    let current = session.current(&agent).await.expect("the agent's session");
    assert_eq!(current.path, Some(at(&outside)), "the agent is on the project it opened");
}

#[tokio::test(start_paused = true)]
async fn an_agent_opens_a_project_only_in_the_projects_folder_without_read_anywhere() {
    let bench = Bench::on_files();
    reach(&bench, (false, true));
    let session = bench.served.session();
    let (cx, agent) = (Bench::person(), Bench::agent());
    let outside = bench.root.path().join("elsewhere.wwt");
    session.project().save_as(&cx, at(&outside)).await.expect("a person's path");
    session
        .project()
        .save_as(&cx, at(&bench.root.path().join("projects").join("inside.wwt")))
        .await
        .expect("a person's path");
    for out in [at(&outside), path("../elsewhere")] {
        assert_eq!(refused(session.open(&agent, out.clone()).await), Some(SessionError::PathRefused), "{out:?}");
    }
    session.open(&agent, path("inside")).await.expect("inside the projects folder");
}

/// A project at `top` that refers, whole, to a new project at `base` by the path `recorded`; both empty.
fn referring(top: &Path, (base, recorded): (&Path, &str)) {
    use sw_capture::eventfull_store::{ProjectOptions, Store, StoreOptions};
    let options = || StoreOptions::new(ProjectOptions { deterministic: false, ..ProjectOptions::deterministic() });
    for file in [top, base] {
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("its folder");
    }
    let below = Store::open(base, options()).expect("the base made");
    let id = below.project().id();
    below.close().expect("closed");
    let store = Store::open(top, options()).expect("the top made");
    store.refer(id, recorded, true).expect("the base referred to");
    store.close().expect("closed");
}

#[tokio::test(start_paused = true)]
async fn an_agents_project_refers_outside_the_projects_folder_only_with_read_anywhere() {
    let bench = Bench::on_files();
    let projects = bench.root.path().join("projects");
    referring(&projects.join("top.wwt"), (&bench.root.path().join("elsewhere/base.wwt"), "../elsewhere/base.wwt"));
    referring(&projects.join("inner.wwt"), (&projects.join("below/base.wwt"), "below/base.wwt"));
    let session = bench.served.session();
    let agent = Bench::agent();

    reach(&bench, (false, true));
    assert_eq!(
        refused(session.open(&agent, path("top")).await),
        Some(SessionError::PathRefused),
        "a reference outside"
    );
    session.open(&agent, path("inner")).await.expect("a reference inside the projects folder");
    reach(&bench, (true, false));
    session.open(&agent, path("top")).await.expect("a read anywhere follows the reference");
}

#[tokio::test(start_paused = true)]
async fn a_session_in_memory_has_no_project_file() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = bench.root.path().join("bench.wwt");
    assert!(matches!(session.project().save_as(&cx, at(&file)).await, Err(CallError::Unavailable(_))), "no file");
    assert!(matches!(session.open(&cx, at(&file)).await, Err(CallError::Unavailable(_))), "no file");
    cycle(&bench).await;
    session.project().discard_and_close(&cx).await.expect("a new session in memory");
    assert!(session.tapes().list(&cx).await.expect("readable").is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_untitled_project_without_tapes_goes_with_the_session() {
    let root = {
        let bench = Bench::on_files();
        bench.served.session().project().spill(&Bench::person()).await.expect("spilled");
        assert_eq!(scratch(&bench).len(), 1, "the untitled project's file");
        let Bench { root, .. } = bench;
        root
    };
    let left = std::fs::read_dir(root.path().join("untitled")).expect("the untitled folder stays").count();
    assert_eq!(left, 0, "nothing to recover, so no folder kept");
}

#[tokio::test(start_paused = true)]
async fn a_project_opened_from_a_file_saves_under_a_new_name() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    cycle(&bench).await;
    session.project().spill(&cx).await.expect("spilled");
    let [spilled] = scratch(&bench).try_into().expect("one scratch file");
    let first = bench.root.path().join("first.wwt");
    session.project().save_as(&cx, at(&first)).await.expect("saved");
    assert!(first.is_file() && scratch(&bench).is_empty(), "moved there, the scratch file gone: {spilled:?}");
    session.project().close(&cx).await.expect("saved");

    session.open(&cx, at(&first)).await.expect("opened");
    let second = bench.root.path().join("second.wwt");
    session.project().save_as(&cx, at(&second)).await.expect("copied");
    let current = session.current(&cx).await.expect("the one session");
    assert_eq!((current.path, current.unsaved), (Some(at(&second)), false));
    assert_eq!(bench.acts().await.len(), 1, "the act read from the copy");
    assert!(first.is_file(), "the first stays");
}

#[tokio::test(start_paused = true)]
async fn a_suggested_path_names_the_first_role_and_is_free() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    cycle(&bench).await;
    let first = session.project().suggest_path(&cx).await.expect("a suggestion");
    let file = PathBuf::from(first.0.as_str());
    assert_eq!(file.parent(), Some(bench.root.path().join("projects").as_path()), "in the projects folder");
    assert!(bench.root.path().join("projects").is_dir(), "made, so the save dialog opens in it");
    let name = file.file_name().and_then(|name| name.to_str()).expect("a name");
    assert!(name.starts_with("pw0-") && name.ends_with(".wwt"), "the role and the date: {name}");
    session.project().save_as(&cx, first.clone()).await.expect("saved there");
    let second = session.project().suggest_path(&cx).await.expect("a suggestion");
    assert!(second.0.as_str().ends_with("-2.wwt"), "the name taken gets a number: {second:?}");
}

#[tokio::test(start_paused = true)]
async fn a_suggested_path_names_the_first_opened_file_before_a_role() {
    let bench = Bench::on_files();
    cycle(&bench).await;
    crate::tapes::open(&bench, "ice crackle.wav", false).await;
    let suggested = bench.served.session().project().suggest_path(&Bench::person()).await.expect("a suggestion");
    let name = Path::new(suggested.0.as_str()).file_name().and_then(|name| name.to_str()).expect("a name");
    assert!(name.starts_with("ice crackle-") && name.ends_with(".wwt"), "the file's name and the date: {name}");
}

#[tokio::test]
async fn the_space_left_on_the_project_s_disk_is_told_and_a_session_in_memory_has_none() {
    let bench = Bench::on_files();
    let cx = Bench::person();
    let left = bench.served.session().project().disk_left(&cx).await.expect("an untitled project");
    assert!(matches!(left, DiskLeftOwned::Free { free } if free.get() == crate::DISK_FREE), "{left:?}");
    let saved = bench.root.path().join("left.eventfull");
    bench.served.session().project().save_as(&cx, at(&saved)).await.expect("saved");
    let left = bench.served.session().project().disk_left(&cx).await.expect("a saved project");
    assert!(matches!(left, DiskLeftOwned::Free { free } if free.get() == crate::DISK_FREE), "{left:?}");

    let bench = Bench::in_memory_within(sw_commands::Limits::default());
    let none = bench.served.session().project().disk_left(&cx).await;
    assert!(matches!(none, Err(CallError::Unavailable(_))), "{none:?}");
}

#[tokio::test(start_paused = true)]
async fn an_agent_saves_a_project_under_a_name_of_a_project_alone() {
    let bench = Bench::on_files();
    // also where it writes anywhere
    reach(&bench, (true, true));
    for name in ["notes.md", ".run.wwt", ".kept/run"] {
        let refused = agent_saves_as(&bench, name).await;
        assert!(matches!(refused, Err(CallError::Common(_))), "an invalid argument, {name}: {refused:?}");
        assert!(!bench.root.path().join("projects").join(name).exists(), "{name}");
    }
}
