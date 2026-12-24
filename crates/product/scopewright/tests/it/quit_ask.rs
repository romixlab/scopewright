//! Closing the app asks for every open project with unsaved changes (PLAT-8): Save, Discard or Cancel, one project
//! after the other, each brought to the front, in the main window and in a window of its own.

use egui::{Key, Modifiers, ViewportCommand};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use futures_lite::future::block_on;
use std::path::Path;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{Session as _, Tapes as _};
use sw_commands::SAVE_TASK;
use sw_session_ui::{ASK_CANCEL, ASK_DISCARD, ASK_SAVE, ASK_TITLE};
use ve_update::Relaunch;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;

use scopewright::session::Session;

use crate::keep::{asks, close_window, cycled, mounted, run_held_save, until, window_commands};
use crate::settled::TestSession;
use crate::tabs::{at, current, focused, two_projects};
use crate::ui::Settled;
use crate::ui::app_on;
use crate::windows::bench_in_its_window;

/// Whether session `id` is open with unsaved changes.
fn unsaved(session: &Session, id: SessionId) -> bool {
    session.commands().session_info(id).is_some_and(|info| info.unsaved)
}

/// How many runs the tapes of the project at `file` hold, read by another process after the app quit.
fn runs_on_tapes(file: &Path) -> usize {
    let elsewhere = tempfile::tempdir().expect("a scratch folder");
    let limits = sw_commands::Limits::default();
    let again = TestSession::on_files("roman", [2; 16], elsewhere.path().to_owned(), limits).expect("an untitled project");
    let id = block_on(again.served().session().open(&CallContext::local(), at(file))).expect("opened");
    let info = again.commands().session_info(id).expect("open");
    assert!(!info.read_only, "the app let go of the file");
    let cx = CallContext::local();
    let tapes = block_on(again.served().session().tapes().list(&cx)).expect("listed");
    tapes.iter().map(|tape| tape.runs.len()).sum()
}

/// The app with the projects `bench`, then `empty`, each in a tab with a recording not saved; `empty` is shown.
fn two_unsaved(root: &Path) -> (TestSession, Harness<'static, Settled>, [SessionId; 2]) {
    let session = two_projects(root);
    let empty = current(&session);
    let mut h = app_on(session.clone());
    until(&mut h, "the empty project's tab", |h| focused(h, "empty"));
    let cx = CallContext::local();
    let bench = block_on(session.served().session().open(&cx, at(&root.join("bench.wwt")))).expect("opened");
    until(&mut h, "the bench's tab, focused", |h| focused(h, "bench"));
    let device = mounted(&session);
    cycled(&session, device);
    block_on(session.served().session().attach(&cx, empty)).expect("open");
    until(&mut h, "the empty project's tab again", |h| focused(h, "empty"));
    cycled(&session, device);
    assert!(unsaved(&session, bench) && unsaved(&session, empty), "a recording of each is not saved");
    (session, h, [bench, empty])
}

/// Waits until the ask is about the project `name`, whose tab is in front.
fn asks_about(h: &mut Harness<'static, Settled>, name: &str) {
    let text = format!("{name} has changes that are not saved.");
    until(h, &text, |h| h.query_by_label(&text).is_some());
    asks(h);
}

/// Answers the ask with `button` once it is on.
pub(crate) fn answer(h: &mut Harness<'static, Settled>, button: &str) {
    until(h, "the ask takes an answer", |h| {
        h.query_by_label(button).is_some_and(|node| !node.accesskit_node().is_disabled())
    });
    h.get_by_label(button).click();
    h.step();
}

/// Steps until the app closes its window.
pub(crate) fn closes(h: &mut Harness<'static, Settled>) {
    until(h, "the window closes", |h| window_commands(h).contains(&ViewportCommand::Close));
    close_window(h);
    assert!(!window_commands(h).contains(&ViewportCommand::CancelClose), "nothing holds the window any more");
}

#[test]
fn a_hidden_tabs_unsaved_recording_is_asked_for_and_saved() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, empty]) = two_unsaved(root.path());
    close_window(&mut h);
    assert!(window_commands(&h).contains(&ViewportCommand::CancelClose), "the window stays for the ask");
    asks_about(&mut h, "empty");
    answer(&mut h, ASK_SAVE);
    asks_about(&mut h, "bench");
    assert!(focused(&h, "bench"), "the project asked about is in front");
    assert!(!unsaved(&session, empty), "the first is saved");
    answer(&mut h, ASK_SAVE);
    closes(&mut h);
    assert!(!unsaved(&session, bench), "the hidden one is saved too");
    eframe::App::on_exit(h.state_mut());
    drop((h, session));
    assert_eq!(runs_on_tapes(&root.path().join("empty.wwt")), 1, "its recording is on a tape");
    assert_eq!(runs_on_tapes(&root.path().join("bench.wwt")), 2, "the sound file and the recording");
}

#[test]
fn a_hidden_tabs_unsaved_recording_is_discarded_on_the_answer() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, _]) = two_unsaved(root.path());
    close_window(&mut h);
    asks_about(&mut h, "empty");
    answer(&mut h, ASK_SAVE);
    asks_about(&mut h, "bench");
    answer(&mut h, ASK_DISCARD);
    closes(&mut h);
    assert!(session.commands().session_info(bench).is_none(), "discarded and closed");
    eframe::App::on_exit(h.state_mut());
    drop((h, session));
    assert_eq!(runs_on_tapes(&root.path().join("bench.wwt")), 1, "the sound file alone");
}

#[test]
fn of_one_discarded_and_one_saved_only_the_saved_gains_its_recording() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, _]) = two_unsaved(root.path());
    close_window(&mut h);
    asks_about(&mut h, "empty");
    answer(&mut h, ASK_DISCARD);
    asks_about(&mut h, "bench");
    answer(&mut h, ASK_SAVE);
    closes(&mut h);
    assert!(!unsaved(&session, bench), "saved");
    eframe::App::on_exit(h.state_mut());
    drop((h, session));
    assert_eq!(runs_on_tapes(&root.path().join("empty.wwt")), 0, "the discarded recording is gone");
    assert_eq!(runs_on_tapes(&root.path().join("bench.wwt")), 2, "the sound file and the recording");
}

#[test]
fn cancel_at_the_second_project_keeps_the_app_open() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, empty]) = two_unsaved(root.path());
    close_window(&mut h);
    asks_about(&mut h, "empty");
    answer(&mut h, ASK_SAVE);
    asks_about(&mut h, "bench");
    answer(&mut h, ASK_CANCEL);
    for _ in 0..crate::keep::FRAMES_MAX {
        h.step();
        assert!(!window_commands(&h).contains(&ViewportCommand::Close), "the app stays open");
    }
    assert!(h.query_by_label(ASK_TITLE).is_none(), "and asks no more");
    assert!(unsaved(&session, bench), "the project is as it was");
    assert!(!unsaved(&session, empty), "a save answered before stays");

    close_window(&mut h);
    asks_about(&mut h, "bench");
}

/// The restart an update's Restart plans, as the top bar of `h` does; the window's close asks first.
fn restart_asked(h: &mut Harness<'static, Settled>) -> Relaunch {
    let (ctx, relaunch) = (h.ctx.clone(), Relaunch::new());
    h.state_mut().app_mut().use_updates(&ctx, crate::updates::newer(), relaunch.clone());
    assert!(relaunch.request(&ctx, "scopewright".into()), "planned");
    close_window(h);
    relaunch
}

#[test]
fn cancel_forgets_the_restart_so_the_next_quit_only_quits() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (_session, mut h, _) = two_unsaved(root.path());
    let relaunch = restart_asked(&mut h);
    asks_about(&mut h, "empty");
    assert!(relaunch.planned().is_some(), "the restart waits for the answers");
    answer(&mut h, ASK_CANCEL);
    until(&mut h, "the ask closes on Cancel", |h| h.query_by_label(ASK_TITLE).is_none());
    assert!(relaunch.planned().is_none(), "cancelled with the quit");

    close_window(&mut h);
    asks_about(&mut h, "empty");
    answer(&mut h, ASK_SAVE);
    asks_about(&mut h, "bench");
    answer(&mut h, ASK_SAVE);
    closes(&mut h);
    assert!(relaunch.planned().is_none(), "the app quits for good");
}

#[test]
fn a_restart_answered_with_save_stays_planned() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (_session, mut h, _) = two_unsaved(root.path());
    let relaunch = restart_asked(&mut h);
    asks_about(&mut h, "empty");
    answer(&mut h, ASK_SAVE);
    asks_about(&mut h, "bench");
    answer(&mut h, ASK_SAVE);
    closes(&mut h);
    assert!(relaunch.planned().is_some(), "the new release starts");
}

#[test]
fn a_project_in_its_own_window_is_asked_for_there() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, bench) = bench_in_its_window(root.path());
    let empty = current(&session);
    let cx = CallContext::local();
    // the device's acts go to the session of the caller: the main window's shows the bench for one act
    block_on(session.served().session().attach(&cx, bench)).expect("open");
    cycled(&session, mounted(&session));
    block_on(session.served().session().attach(&cx, empty)).expect("open");
    until(&mut h, "the main window on the empty project", |h| focused(h, "empty"));
    assert!(unsaved(&session, bench) && !unsaved(&session, empty), "only the bench is unsaved");

    close_window(&mut h);
    asks_about(&mut h, "bench");
    assert_eq!(h.state().app().windowed(), [bench], "it stays in its window");
    assert_eq!(current(&session), empty, "the main window stays on its project");
    answer(&mut h, ASK_CANCEL);
    until(&mut h, "the ask closes on Cancel", |h| h.query_by_label(ASK_TITLE).is_none());
    assert!(unsaved(&session, bench), "the project is as it was");

    close_window(&mut h);
    asks_about(&mut h, "bench");
    answer(&mut h, ASK_SAVE);
    closes(&mut h);
    assert!(!unsaved(&session, bench), "saved");
}

#[test]
fn a_hidden_tabs_running_save_is_waited_for() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let place = (root.path().to_owned(), sw_commands::Limits::default());
    let (session, tasks) = TestSession::on_files_holding("roman", [1; 16], place, SAVE_TASK).expect("an untitled project");
    let mut h = app_on(session.clone());
    let saved = current(&session);
    cycled(&session, mounted(&session));
    h.state_mut().app_mut().use_picker(Arc::new(crate::open::TakesSuggested));
    let is_saving = |session: &Session| session.commands().unfinished().iter().any(|found| found.saving);
    until(&mut h, "the bar shows the session", |h| h.query_by_label_contains("RAM").is_some());
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    until(&mut h, "the save runs", |_| is_saving(&session));
    let name = MaxLen::new("next".to_owned()).expect("short");
    let other = block_on(session.served().session().new(&CallContext::local(), name)).expect("a new session");
    until(&mut h, "the new session's tab in front", |_| current(&session) == other);

    close_window(&mut h);
    for _ in 0..crate::keep::FRAMES_MAX {
        assert!(!window_commands(&h).contains(&ViewportCommand::Close), "the window waits for the save");
        assert!(h.query_by_label(ASK_TITLE).is_none(), "nothing to ask: the save is on its way");
        h.step();
    }
    run_held_save(&tasks);
    closes(&mut h);
    assert!(!unsaved(&session, saved), "saved");
}

#[test]
fn cancel_after_a_discard_leaves_both_projects_as_they_were() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, empty]) = two_unsaved(root.path());
    close_window(&mut h);
    asks_about(&mut h, "empty");
    answer(&mut h, ASK_DISCARD);
    asks_about(&mut h, "bench");
    assert!(unsaved(&session, empty), "a discard waits for the last answer");
    answer(&mut h, ASK_CANCEL);
    for _ in 0..crate::keep::FRAMES_MAX {
        h.step();
        assert!(!window_commands(&h).contains(&ViewportCommand::Close), "the app stays open");
    }
    assert!(unsaved(&session, empty) && unsaved(&session, bench), "both still have their recording");

    // the discard is forgotten: both are asked about again, and both saved
    close_window(&mut h);
    asks_about(&mut h, "bench");
    answer(&mut h, ASK_SAVE);
    asks_about(&mut h, "empty");
    answer(&mut h, ASK_SAVE);
    closes(&mut h);
    eframe::App::on_exit(h.state_mut());
    drop((h, session));
    assert_eq!(runs_on_tapes(&root.path().join("empty.wwt")), 1, "the recording discarded first is on a tape");
}

#[test]
fn both_projects_discarded_go_at_the_last_answer() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, empty]) = two_unsaved(root.path());
    close_window(&mut h);
    asks_about(&mut h, "empty");
    answer(&mut h, ASK_DISCARD);
    asks_about(&mut h, "bench");
    answer(&mut h, ASK_DISCARD);
    closes(&mut h);
    assert!(!unsaved(&session, bench) && !unsaved(&session, empty), "nothing unsaved is left");
    eframe::App::on_exit(h.state_mut());
    drop((h, session));
    assert_eq!(runs_on_tapes(&root.path().join("empty.wwt")), 0, "its recording is gone");
    assert_eq!(runs_on_tapes(&root.path().join("bench.wwt")), 1, "the sound file alone");
}

#[test]
fn a_discard_that_fails_keeps_the_app_open_and_says_so() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, empty]) = two_unsaved(root.path());
    // the discard makes its calls on a connection as a window's: none is free
    let taken: Vec<_> = core::iter::from_fn(|| session.commands().window().ok()).collect();
    let relaunch = restart_asked(&mut h);
    asks_about(&mut h, "empty");
    answer(&mut h, ASK_DISCARD);
    asks_about(&mut h, "bench");
    answer(&mut h, ASK_DISCARD);
    until(&mut h, "the app says why it stays", |h| h.query_by_label_contains("The app stays open").is_some());
    for _ in 0..crate::keep::FRAMES_MAX {
        assert!(!window_commands(&h).contains(&ViewportCommand::Close), "the app stays open");
        h.step();
    }
    assert!(unsaved(&session, empty) && unsaved(&session, bench), "nothing was discarded");
    assert!(relaunch.planned().is_none(), "the restart is off with the quit");

    drop(taken);
    close_window(&mut h);
    asks_about(&mut h, "bench");
}
