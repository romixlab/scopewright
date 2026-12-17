//! The session's keeping (PLAT-8): its size and place on the bottom bar, and closing it with unsaved changes asks
//! Save, Discard or Cancel, from the File menu's Close session and from the window's close button.

use egui::{Key, Modifiers, ViewportEvent, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use sw_fake_device::{FakePortwright, vbus_cycle_args, vbus_cycle_path};
use sw_session_ui::{ASK_CANCEL, ASK_DISCARD, ASK_SAVE, ASK_TITLE};
use wire_weaver::CallContext;
use ww_si::Millis;

use scopewright::App;
use scopewright::session::Session;

use crate::ui::app_on;

/// How many frames an answer of the session may take.
const FRAMES_MAX: usize = 40;

/// `session` with a fake Portwright under role `pw0`, cycled once by the person: a tape not saved.
pub(crate) fn with_data(session: &Session) {
    let index = session.commands().mount("pw0", Arc::new(FakePortwright::new())).expect("pw0 is a role");
    let cx = CallContext::local();
    let slot = block_on(session.served().devices(&cx, index)).expect("pw0 is there");
    let args = vbus_cycle_args(Millis::new(200)).expect("the arguments serialize");
    block_on(slot.call(&cx, &vbus_cycle_path(), args)).expect("the cycle runs");
}

/// Whether the session of `session` has unsaved changes.
fn unsaved(session: &Session) -> bool {
    block_on(session.served().session().current(&CallContext::local()))
        .expect("the one session")
        .unsaved
}

/// Steps frames until `shown` holds, at most [FRAMES_MAX].
pub(crate) fn until(h: &mut Harness<'static, App>, what: &str, shown: impl Fn(&Harness<'static, App>) -> bool) {
    for _ in 0..FRAMES_MAX {
        if shown(h) {
            return;
        }
        h.step();
    }
    panic!("{what} within {FRAMES_MAX} frames");
}

/// The app over a session with unsaved data, the ask not open.
fn app_with_data(session: &Session) -> Harness<'static, App> {
    with_data(session);
    let mut h = app_on(session.clone());
    until(&mut h, "the bottom bar shows the session in RAM", |h| h.query_by_label_contains("RAM").is_some());
    assert!(h.query_by_label(ASK_TITLE).is_none(), "nothing asks before a close");
    h
}

/// The ask is open with its three choices.
pub(crate) fn asks(h: &mut Harness<'static, App>) {
    until(h, "the close ask", |h| h.query_by_label(ASK_TITLE).is_some());
    h.get_by_label(ASK_SAVE);
    h.get_by_label(ASK_DISCARD);
    h.get_by_label(ASK_CANCEL);
}

#[test]
fn closing_an_unsaved_session_asks_save_discard_or_cancel() {
    let session = Session::new("roman", [1; 16]);
    let mut h = app_with_data(&session);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    asks(&mut h);

    h.get_by_label(ASK_CANCEL).click();
    until(&mut h, "the ask closes on Cancel", |h| h.query_by_label(ASK_TITLE).is_none());
    assert!(unsaved(&session), "Cancel keeps the session as it was");

    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    asks(&mut h);
    h.get_by_label(ASK_DISCARD).click();
    until(&mut h, "the ask closes on Discard", |h| h.query_by_label(ASK_TITLE).is_none());
    assert!(!unsaved(&session), "the session closed and a new, empty one took its place");
}

#[test]
fn closing_the_window_with_unsaved_changes_asks_first() {
    let session = Session::new("roman", [1; 16]);
    let mut h = app_with_data(&session);
    h.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
    h.step();
    asks(&mut h);
    let without_disk = h.get_by_label(ASK_SAVE);
    assert!(without_disk.accesskit_node().is_disabled(), "a session without a disk has nowhere to save");
    h.get_by_label(ASK_CANCEL).click();
    until(&mut h, "the ask closes on Cancel", |h| h.query_by_label(ASK_TITLE).is_none());
    assert!(unsaved(&session), "the window stays, the session as it was");
}

#[test]
fn save_in_the_ask_saves_to_the_suggested_path_then_closes() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = Session::on_files("roman", [1; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("an untitled project");
    let mut h = app_with_data(&session);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    asks(&mut h);
    h.get_by_label(ASK_SAVE).click();
    until(&mut h, "the ask closes on Save", |h| h.query_by_label(ASK_TITLE).is_none());

    let saved: Vec<_> = std::fs::read_dir(root.path().join("projects")).expect("the projects folder").collect();
    assert_eq!(saved.len(), 1, "one project saved under its suggested name");
    let name = saved[0].as_ref().expect("an entry").file_name();
    assert!(name.to_string_lossy().starts_with("pw0-"), "named after the first role: {name:?}");
    assert!(!unsaved(&session), "the session closed after its save");
}
