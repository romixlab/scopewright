//! The File menu's project commands (PLAT-8): Save as…, and Save of a session never saved, ask the save dialog for a
//! name and a folder, and save there.

use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT as _, Queryable};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_commands::{Limits, OPEN_TASK};
use wire_weaver::CallContext;
use wire_weaver::ww_api::prelude::MaxLen;

use crate::keep::{FRAMES_MAX, until, with_data};
use crate::open::Answers;
use crate::settled::TestSession;
use crate::ui::app_on;

/// Ctrl+Shift+S is File, Save as…: the dialog is offered the suggested free name in the projects folder, and the
/// session is saved to the path it answers, outside that folder as well.
#[test]
fn save_as_asks_the_dialog_for_a_path_and_saves_there() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let elsewhere = tempfile::tempdir().expect("another folder");
    let session = TestSession::on_files("roman", [1; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    with_data(&session);
    let mut h = app_on(session);
    let chosen = elsewhere.path().join("bench.wwt");
    let picker = Arc::new(Answers::new(chosen.clone()));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    until(&mut h, "the save reports", |h| h.query_by_label_contains("Saved as").is_some());
    assert!(chosen.exists(), "the project is where the dialog said");
    let [suggested] = picker.suggested().try_into().expect("one dialog");
    assert!(
        suggested.starts_with(root.path().join("projects")),
        "the dialog starts in the projects folder: {suggested:?}"
    );
    assert_eq!(suggested.extension().and_then(|e| e.to_str()), Some("wwt"));
}

/// Ctrl+S on a session never saved asks the save dialog, which opens in the projects folder that Open projects
/// folder shows, and saves to the path it answers; nothing is written without the person's pick.
#[test]
fn save_of_an_untitled_session_asks_the_dialog_in_the_projects_folder() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let elsewhere = tempfile::tempdir().expect("another folder");
    let session = TestSession::on_files("roman", [1; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    with_data(&session);
    let mut h = app_on(session.clone());
    let chosen = elsewhere.path().join("picked.wwt");
    let picker = Arc::new(Answers::new(chosen.clone()));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    until(&mut h, "the save reports", |h| h.query_by_label_contains("Saved as").is_some());
    let [suggested] = picker.suggested().try_into().expect("Save asked the dialog once");
    let projects = root.path().join("projects");
    assert_eq!(suggested.parent(), Some(projects.as_path()), "the dialog opens in the projects folder");
    assert!(projects.is_dir(), "made, so the dialog can open in it");
    assert!(chosen.exists(), "the project is where the person picked");
    let current = block_on(session.served().session().current(&CallContext::local())).expect("the one session");
    assert_eq!(current.path.map(|path| path.0.into_inner()), chosen.to_str().map(str::to_owned), "it goes on there");
}

/// A dialog closed without a pick saves nothing.
#[test]
fn closing_the_save_dialog_saves_nothing() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::on_files("roman", [1; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    with_data(&session);
    let mut h = app_on(session);
    let picker = Arc::new(Answers::several(Vec::new()));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    until(&mut h, "the dialog is asked", |_| !picker.suggested().is_empty());
    h.run_steps(10);
    assert!(h.query_by_label_contains("Saved as").is_none(), "no save");
    assert!(
        !root.path().join("projects").read_dir().is_ok_and(|mut dir| dir.next().is_some()),
        "no project file"
    );
}

/// A saved project at `root`/projects/`name`.wwt, and an untitled one a crash left: both with a comment.
pub(crate) fn saved_and_untitled(root: &std::path::Path, name: &str) {
    let saved = TestSession::on_files("roman", [3; 16], root.to_owned(), Limits::default()).expect("an untitled project");
    crate::recover::commented(&saved);
    let file = root.join("projects").join(format!("{name}.wwt"));
    let path = MaxLen::new(file.to_str().expect("text").to_owned())
        .map(sw_api::sw_session_api::ProjectPathOwned)
        .expect("short");
    block_on(saved.served().session().project().save_as(&CallContext::local(), path)).expect("saved");
    for _ in 0..500 {
        if file.exists() && !crate::keep::unsaved(&saved) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let crashed = TestSession::on_files("roman", [5; 16], root.to_owned(), Limits::default()).expect("an untitled project");
    crate::recover::commented(&crashed);
    block_on(crashed.served().session().project().spill(&CallContext::local())).expect("spilled");
    // As the app's exit does: a session only dropped may hold its file a moment longer, and it opens read-only.
    saved.commands().quit();
    crashed.commands().quit();
}

/// File, Recent lists the saved project and the autosaved untitled one, each marked which it is; a click opens it.
#[test]
fn file_recent_lists_saved_and_untitled_projects_and_opens_one() {
    let root = tempfile::tempdir().expect("a scratch folder");
    saved_and_untitled(root.path(), "bench");
    assert!(root.path().join("projects/bench.wwt").exists(), "the saved project is on disk");
    let session = TestSession::on_files("roman", [6; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    let mut h = app_on(session);
    h.run_steps(4);
    h.get_by_label("File").click();
    h.run_steps(2);
    crate::picture::picture(&mut h, "file_menu");
    h.get_by_label("Recent").click();
    h.run_steps(30);
    crate::picture::picture(&mut h, "file_recent");
    until(&mut h, "both kinds are listed", |h| {
        h.query_by_label_contains("untitled, ").is_some() && h.query_by_label("bench").is_some()
    });
    h.run_steps(2);
    crate::picture::picture(&mut h, "file_recent");
    h.get_by_label_contains("bench").click();
    until(&mut h, "the project opens in a tab of its own", |h| {
        h.query_all_by_label("bench").count() > 0 && h.query_by_label("Recent").is_none()
    });
}

/// A project named on the command line lies anywhere: the next start lists it in File, Recent as any other.
#[test]
fn a_project_opened_from_the_command_line_is_recent_at_the_next_start() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let elsewhere = tempfile::tempdir().expect("another folder");
    saved_and_untitled(root.path(), "bench");
    let given = elsewhere.path().join("given.wwt");
    std::fs::copy(root.path().join("projects/bench.wwt"), &given).expect("a project elsewhere");
    let start = |record| TestSession::on_files("roman", record, root.path().to_owned(), Limits::default()).expect("an untitled project");

    let session = start([6; 16]);
    let mut h = app_on(session.clone());
    h.state_mut().app_mut().open_file(given);
    until(&mut h, "the project opens", |_| {
        let open = block_on(session.served().session().list(&CallContext::local()));
        open.is_ok_and(|open| open.iter().any(|project| project.name.as_str() == "given"))
    });
    drop(h);
    session.commands().quit();

    let mut h = app_on(start([7; 16]));
    h.run_steps(4);
    h.get_by_label("File").click();
    h.run_steps(3);
    h.get_by_label("Recent").click();
    until(&mut h, "it is listed", |h| h.query_by_label("given").is_some());
}

/// File, Recent opens a project off the window's thread (PLAT-53): while the test holds the open's disk work, frames
/// go on and the menus answer; once it runs, the project shows in a tab of its own.
#[test]
fn frames_go_on_while_a_project_opens_from_recent() {
    let root = tempfile::tempdir().expect("a scratch folder");
    saved_and_untitled(root.path(), "bench");
    let (session, tasks) = TestSession::on_files_holding("roman", [6; 16], (root.path().to_owned(), Limits::default()), OPEN_TASK)
        .expect("an untitled project");
    let mut h = app_on(session);
    h.run_steps(4);
    h.get_by_label("File").click();
    h.run_steps(2);
    h.get_by_label("Recent").click();
    until(&mut h, "the saved project is listed", |h| h.query_by_label("bench").is_some());
    h.get_by_label_contains("bench").click();
    until(&mut h, "the open waits on its disk work", |_| tasks.has_held());
    for _ in 0..FRAMES_MAX {
        h.step();
    }
    assert!(h.query_all_by_label("bench").next().is_none(), "the project is not open before its disk work runs");
    h.get_by_label("File").click();
    h.run_steps(2);
    assert!(h.query_by_label("Recent").is_some(), "the menus answer while the project opens");
    h.key_press(Key::Escape);
    let mut work = tasks.take().expect("the open is held");
    assert!(block_on(futures_lite::future::poll_once(work.as_mut())).is_some(), "the disk work runs at once");
    until(&mut h, "the project opens in a tab of its own", |h| h.query_all_by_label("bench").count() > 0);
}

/// A double-click on the project's tab edits its name in place; Enter names the project, which is saved under that
/// name in the projects folder afterwards (FILE-14).
#[test]
fn double_clicking_the_tab_names_the_project_and_its_save_takes_the_name() {
    use egui::{Event, PointerButton};
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::on_files("roman", [1; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    let mut h = app_on(session.clone());
    h.run_steps(3);
    let at = h
        .query_all_by_label("untitled")
        .find(|n| n.accesskit_node().toggled().is_some())
        .expect("the project's tab")
        .rect()
        .center();
    // A step lasts a quarter of a second: a double-click may be slower than the default.
    h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 1.0);
    h.hover_at(at);
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            h.step();
        }
    }
    h.run_steps(3);
    h.event(Event::Text("bench".to_owned()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(10);
    until(&mut h, "the tab shows the new name", |h| {
        h.query_all_by_label("bench").any(|n| n.accesskit_node().toggled().is_some())
    });
    let cx = CallContext::local();
    let suggested = block_on(session.served().session().project().suggest_path(&cx)).expect("a path");
    assert!(suggested.0.as_str().ends_with("/projects/bench.wwt"), "{}", suggested.0.as_str());
}
