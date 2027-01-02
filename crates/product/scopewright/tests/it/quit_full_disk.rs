//! Closing a project or the app while the disk has no room for the newest data of a recording (REC-27): the close ask says how much
//! it is, tries again, and loses it only after a second click.

use egui::{Key, Modifiers, ViewportCommand};
use egui_kittest::kittest::Queryable as _;
use eventfull_store::OpLog;
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Project as _, Session as _, Unwritten};
use sw_session_ui::{ASK_CANCEL, ASK_ELSEWHERE, ASK_FULL_TITLE, ASK_TRY_AGAIN, ask_lose, ask_lose_for_good};
use wire_weaver::CallContext;

use crate::keep::{close_window, until, while_drawn, window_commands};
use crate::keep_now::{App, record_ruled, ruled, stop};
use crate::quit_ask::{answer as click, closes};
use crate::settled::TestSession;
use crate::tabs::at;

/// The app over a saved project with a recording under a keep rule that ended, and a disk without room.
fn full(root: &Path) -> (TestSession, App, OpLog) {
    let disk = OpLog::of(root);
    let session = TestSession::on_files("roman", [1; 16], root.to_owned(), sw_commands::Limits::default()).expect("an untitled project");
    let (mut h, device, _) = ruled(&session);
    let served = session.served();
    let (area, cx) = (served.session(), CallContext::local());
    while_drawn(&mut h, area.project().save_as(&cx, at(&root.join("long.wwt")))).expect("saved");
    record_ruled(&mut h, &session, &device);
    stop(&session);
    while_drawn(&mut h, area.project().save(&cx)).expect("there is room");
    record_ruled(&mut h, &session, &device);
    fill(&session, &disk);
    (session, h, disk)
}

fn fill(session: &TestSession, disk: &OpLog) {
    disk.give_room(Some(0));
    session.commands().use_disk(|_folder| Ok(0));
}

fn make_room(session: &TestSession, disk: &OpLog) {
    disk.give_room(None);
    session.commands().use_disk(|_folder| Ok(1 << 40));
}

fn unwritten(session: &TestSession) -> Option<Unwritten> {
    let served = session.served();
    let storage = futures_lite::future::block_on(served.session().project().storage(&CallContext::local()));
    storage.expect("readable").unwritten
}

/// Answers the ask with `button` once it is there and has its size: a click beside it would cancel.
fn answer(h: &mut App, button: &str) {
    until(h, "the ask has the button", |h| h.query_by_label(button).is_some());
    h.run_steps(4);
    click(h, button);
}

/// Waits for the ask about the full disk; the bytes it names.
fn asks_full(h: &mut App, session: &TestSession) -> u64 {
    until(h, "the ask says that the disk is full", |h| h.query_by_label(ASK_FULL_TITLE).is_some());
    let left = unwritten(session).expect("data waits").left.get();
    until(h, "the ask takes an answer", |h| h.query_by_label(&ask_lose(left)).is_some());
    assert!(h.query_by_label_contains("are in RAM only").is_some(), "how much it is");
    assert!(h.query_by_label_contains("long.wwt lacks").is_some(), "what the disk lacks");
    assert!(h.query_by_label(ASK_ELSEWHERE).is_some(), "shown, and off with its reason");
    left
}

/// Answers the ask of a project with unsaved changes, whose save finds no room.
fn saves_without_room(h: &mut App) {
    answer(h, sw_session_ui::ASK_SAVE);
}

#[test]
fn a_quit_on_a_full_disk_is_cancelled_and_then_tried_again() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, disk) = full(root.path());
    stop(&session);
    close_window(&mut h);
    saves_without_room(&mut h);
    asks_full(&mut h, &session);
    answer(&mut h, ASK_CANCEL);
    h.run_steps(8);
    assert!(!window_commands(&h).contains(&ViewportCommand::Close), "the app stays open");
    assert!(unwritten(&session).is_some(), "nothing was lost");

    close_window(&mut h);
    asks_full(&mut h, &session);
    make_room(&session, &disk);
    answer(&mut h, ASK_TRY_AGAIN);
    closes(&mut h);
    assert_eq!(unwritten(&session), None, "the disk has all");
}

/// A recording that runs in a saved project ends with the quit, and its data is asked about only as the disk refuses it.
#[test]
fn a_quit_while_it_records_asks_once_the_disk_refuses_the_data() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, disk) = full(root.path());
    let served = session.served();
    while_drawn(&mut h, served.session().project().save(&CallContext::local())).expect("a recording goes on through a save");
    close_window(&mut h);
    asks_full(&mut h, &session);
    make_room(&session, &disk);
    answer(&mut h, ASK_TRY_AGAIN);
    closes(&mut h);
    assert_eq!(unwritten(&session), None, "the disk has all");
}

#[test]
fn a_close_on_a_full_disk_loses_the_data_only_after_a_second_click() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, _disk) = full(root.path());
    stop(&session);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    saves_without_room(&mut h);
    let left = asks_full(&mut h, &session);
    answer(&mut h, &ask_lose(left));
    assert_eq!(unwritten(&session).expect("the first click loses nothing").left.get(), left);
    answer(&mut h, &ask_lose_for_good(left));
    until(&mut h, "the project closed", |_| {
        session.commands().session_info(sw_commands::SESSION).is_some_and(|info| info.path.is_none())
    });
    until(&mut h, "nothing is asked any more", |h| h.query_by_label(ASK_FULL_TITLE).is_none());
}
