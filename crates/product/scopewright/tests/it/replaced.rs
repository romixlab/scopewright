//! A project opened or made takes the place of the untitled one the person has not touched (PLAT-73); one with a
//! comment, a name or a colour of its own stays.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::path::Path;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_commands::Limits;
use sw_fake_device::FakePortwright;
use sw_session_ui::NEW_PROJECT;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;
use ww_si::Index;

use crate::keep::until;
use crate::projects::saved_and_untitled;
use crate::settled::TestSession;
use crate::tabs::{current, open};
use crate::ui::{Settled, app_on};

/// The saved project the tests open.
const SAVED: &str = "bench";

/// A new start on files under `root`, where the projects folder holds [SAVED], and its untitled session.
fn started(root: &Path) -> (TestSession, SessionId) {
    saved_and_untitled(root, SAVED);
    let session = TestSession::on_files("roman", [6; 16], root.to_owned(), Limits::default()).expect("an untitled project");
    let untitled = current(&session);
    (session, untitled)
}

/// Opens [SAVED] as the person does: File, Recent, its entry.
fn open_from_recent(h: &mut Harness<'static, Settled>) {
    h.get_by_label("File").click();
    h.run_steps(3);
    h.get_by_label("Recent").click();
    until(h, "the project listed", |h| h.query_by_label_contains(SAVED).is_some());
    h.run_steps(2);
    h.get_by_label_contains(SAVED).click();
    h.run_steps(30);
}

/// The names of the open sessions.
fn names(session: &TestSession) -> Vec<String> {
    open(session).into_iter().map(|(_, name)| name).collect()
}

#[test]
fn a_recent_project_replaces_an_untouched_untitled_one() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, _) = started(root.path());
    let mut h = app_on(session.clone());
    h.run_steps(4);
    open_from_recent(&mut h);
    assert_eq!(names(&session), [SAVED]);
}

#[test]
fn an_open_device_view_does_not_keep_the_untouched_one() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, _) = started(root.path());
    session.commands().mount("pw0", Arc::new(FakePortwright::new())).expect("a new role");
    let mut h = app_on(session.clone());
    h.state_mut()
        .app_mut()
        .shell_mut()
        .open_widget(Box::new(sw_tree_ui::DeviceApiWidget::new("pw0".to_owned())));
    until(&mut h, "the view on a caller of its own", |_| {
        let actors = session.commands().actors();
        actors.connections().into_iter().any(|connection| actors.asks_on(connection))
    });
    open_from_recent(&mut h);
    assert_eq!(names(&session), [SAVED]);
}

#[test]
fn a_new_project_replaces_an_untouched_untitled_one() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, untitled) = started(root.path());
    let mut h = app_on(session.clone());
    h.run_steps(4);
    h.get_by_label(NEW_PROJECT).click();
    until(&mut h, "the new session", |_| current(&session) != untitled);
    h.run_steps(4);
    assert_eq!(open(&session).len(), 1, "{:?}", open(&session));
}

#[test]
fn a_touched_untitled_project_stays() {
    let comment = |session: &TestSession, _| crate::recover::commented(session);
    let rename = |session: &TestSession, _| {
        let name = MaxLen::new("probe notes".to_owned()).expect("short");
        block_on(session.served().session().project().rename(&CallContext::local(), name)).expect("a free name");
    };
    let recolour = |session: &TestSession, id| {
        block_on(session.served().session().set_colour(&CallContext::local(), id, Index::new(3))).expect("in the palette");
    };
    let touches: [(&str, &dyn Fn(&TestSession, SessionId)); 3] = [("a comment", &comment), ("a name", &rename), ("a colour", &recolour)];
    for (what, touch) in touches {
        let root = tempfile::tempdir().expect("a scratch folder");
        let (session, untitled) = started(root.path());
        touch(&session, untitled);
        let mut h = app_on(session.clone());
        h.run_steps(4);
        open_from_recent(&mut h);
        let open = open(&session);
        assert_eq!(open.len(), 2, "{what} keeps it: {open:?}");
        assert!(open.iter().any(|(id, _)| *id == untitled), "{what} keeps it: {open:?}");
    }
}
