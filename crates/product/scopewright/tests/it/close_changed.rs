//! A change between the save and the close of a project (PLAT-8): the window asks about it again, shows no error and loses
//! nothing. The test makes the change at a set point between two frames.

use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{SessionTime, TargetOwned};
use sw_api::sw_session_api::{Project as _, ProjectPathOwned, Session as _, Threads as _, UserItemKindOwned};
use sw_commands::{Limits, SAVE_TASK, SESSION};
use sw_session_host::HeldTasks;
use sw_session_ui::{ASK_CHANGED, ASK_SAVE, ASK_TITLE};
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;

use crate::keep::{FRAMES_MAX, app_with_data, asks, run_held_save, shows, unsaved, until, while_drawn};
use crate::quit_ask::answer;
use crate::settled::TestSession;
use crate::tabs::at;
use crate::ui::Settled;

/// The change that comes late.
const LATE: &str = "seen at the last moment";

/// The person comments on the session: a change no save has.
fn comment(session: &TestSession) {
    let on = MaxLen::new(vec![TargetOwned::Time(SessionTime::new(Nanos::new(10)))]).expect("one place");
    let text = MaxLen::new(LATE.to_owned()).expect("short");
    let tags = MaxLen::new(Vec::new()).expect("none");
    block_on(session.served().session().threads().comment(&CallContext::local(), on, text, tags)).expect("put");
    assert!(unsaved(session), "a comment is a change to save");
}

/// The comments of the project at `file`, opened anew.
fn comments(session: &TestSession, file: ProjectPathOwned) -> Vec<String> {
    let cx = CallContext::local();
    block_on(session.served().session().open(&cx, file)).expect("opened");
    let page = block_on(session.served().session().threads().user_items(&cx, None, 50)).expect("readable");
    let said = page.items.iter().filter_map(|item| match &item.what {
        UserItemKindOwned::Comment { text, .. } => Some(text.as_str().to_owned()),
        UserItemKindOwned::Marker { .. } | UserItemKindOwned::Unknown(_) => None,
    });
    said.collect()
}

/// Where the window's project is saved.
fn saved_at(session: &TestSession) -> Option<ProjectPathOwned> {
    session.commands().session_info(SESSION).and_then(|info| info.path)
}

/// Ctrl+W goes down within the very next frame, so the window takes no read between what came before and the key.
fn close_in_one_frame(h: &mut Harness<'static, Settled>) {
    let key = |pressed, modifiers| Event::Key {
        key: Key::W,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    h.input_mut()
        .events
        .extend([Event::ModifiersChanged(Modifiers::COMMAND), key(true, Modifiers::COMMAND)]);
    h.step();
    h.input_mut()
        .events
        .extend([key(false, Modifiers::COMMAND), Event::ModifiersChanged(Modifiers::NONE)]);
    h.step();
}

/// The save that the ask sent, run to its end between two frames.
fn save_ends(h: &mut Harness<'static, Settled>, tasks: &HeldTasks) {
    until(h, "the save is held", |_| tasks.has_held());
    run_held_save(tasks);
}

fn closed(h: &mut Harness<'static, Settled>, session: &TestSession) {
    until(h, "the project closed", |_| saved_at(session).is_none());
    until(h, "nothing is asked any more", |h| !shows(h, ASK_TITLE));
    assert!(!shows(h, "Close failed"), "no error on the way");
}

#[test]
fn a_change_the_window_has_not_read_yet_is_asked_about() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::on_files("roman", [1; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    let mut h = app_with_data(&session);
    let file = at(&root.path().join("bench.wwt"));
    let (served, cx) = (session.served(), CallContext::local());
    while_drawn(&mut h, served.session().project().save_as(&cx, file.clone())).expect("saved");
    // the window reads the project as saved
    h.run_steps(FRAMES_MAX);
    assert!(!unsaved(&session), "all is saved");

    comment(&session);
    close_in_one_frame(&mut h);
    asks(&mut h);
    assert!(!shows(&h, "Close failed"), "the person is asked, and sees no error");
    assert!(saved_at(&session).is_some(), "the project is still open");
    answer(&mut h, ASK_SAVE);
    closed(&mut h, &session);
    assert_eq!(comments(&session, file), [LATE]);
}

#[test]
fn a_change_between_the_save_and_the_close_is_asked_about_again() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let place = (root.path().to_owned(), Limits::default());
    let (session, tasks) = TestSession::on_files_holding("roman", [1; 16], place, SAVE_TASK).expect("an untitled project");
    let mut h = app_with_data(&session);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    asks(&mut h);
    answer(&mut h, ASK_SAVE);
    save_ends(&mut h, &tasks);
    // the window sends the close at its next frame
    comment(&session);

    until(&mut h, "the ask tells of the change", |h| shows(h, ASK_CHANGED));
    asks(&mut h);
    assert!(!shows(&h, "Close failed"), "the person is asked, and sees no error");
    let file = saved_at(&session).expect("the project is still open, saved once");
    answer(&mut h, ASK_SAVE);
    save_ends(&mut h, &tasks);
    closed(&mut h, &session);
    assert_eq!(comments(&session, file), [LATE]);
}
