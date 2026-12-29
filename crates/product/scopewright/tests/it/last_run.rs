//! What the start after an ended desktop says stays on the bottom bar until it was read (PLAT-85), with a file named on the
//! command line and without one, and offers to open the projects that were open.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::path::{Path, PathBuf};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use sw_commands::Limits;
use wire_weaver::CallContext;

use crate::keep::until;
use crate::projects::saved_and_untitled;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};

/// What the message says in these tests.
const TEXT: &str = "The desktop ended its connection to the last run. What was open is kept";
/// The words of the bar's item.
const ITEM: &str = "The desktop ended the last run";

/// The app as it starts after a desktop that ended while the project [bench] was open.
fn started_after(root: &Path) -> (TestSession, Harness<'static, Settled>, PathBuf) {
    saved_and_untitled(root, "bench");
    let file = root.join("projects").join("bench.wwt");
    let session = TestSession::on_files("roman", [6; 16], root.to_owned(), Limits::default()).expect("an untitled project");
    let h = app_on(session.clone());
    let was_open = vec![file.to_str().expect("text").to_owned()];
    h.state().app_mut().tell_desktop_ended(TEXT, was_open);
    (session, h, file)
}

/// Waits until the project `bench` is open in `session`.
fn bench_opens(h: &mut Harness<'static, Settled>, session: &TestSession) {
    until(h, "the project opens", |_| {
        let open = block_on(session.served().session().list(&CallContext::local()));
        open.is_ok_and(|open| open.iter().any(|project| project.name.as_str() == "bench"))
    });
}

/// Opens the item's popover.
fn read(h: &mut Harness<'static, Settled>) {
    until(h, "the item shows", |h| h.query_by_label(ITEM).is_some());
    h.get_by_label(ITEM).click();
    until(h, "the popover shows", |h| h.query_by_label("Got it").is_some());
    // The popover's first frame is a sizing pass: its content is there but disabled, so a click waits one more.
    h.step();
}

#[test]
fn with_a_file_the_message_stays_after_the_project_opened_until_it_was_read() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, file) = started_after(root.path());
    h.state().app_mut().open_file(file);
    bench_opens(&mut h, &session);
    until(&mut h, "the bar says so", |h| h.query_by_label_contains("Opened the project").is_some());
    h.run_steps(8);

    read(&mut h);
    assert!(h.query_by_label_contains("What was open is kept").is_some(), "it is told in full");
    until(&mut h, "what is open already is not offered", |h| {
        h.get_by_label("Open").accesskit_node().is_disabled()
    });
    h.get_by_label("Got it").click();
    until(&mut h, "read, it goes", |h| h.query_by_label(ITEM).is_none());
}

#[test]
fn without_a_file_the_message_opens_what_was_open() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, _) = started_after(root.path());
    read(&mut h);
    h.get_by_label("Open").click();
    bench_opens(&mut h, &session);
    until(&mut h, "with all of it open, the item goes", |h| h.query_by_label(ITEM).is_none());
}
