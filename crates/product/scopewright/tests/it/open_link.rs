//! A link to a place in a recording, opened in the real app (PLAT-86): a file it names is opened only after a question, a
//! project known here at once, and one that is missing is asked for.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use scopewright::{AGREE_TITLE, DONT_OPEN, FIND, LINK_FIELD, MISSING_TITLE, OPEN_IT, TYPE_TITLE};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_address::Place;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use sw_capture::eventfull_store::ProjectFile;
use sw_commands::Limits;
use wire_weaver::CallContext;

use crate::keep::{FRAMES_MAX, until};
use crate::open::Answers;
use crate::projects::saved_and_untitled;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};

type App = Harness<'static, Settled>;

/// An app that keeps its files in `root`.
fn started(root: &Path) -> (App, TestSession) {
    let session = TestSession::on_files("roman", [6; 16], root.to_owned(), Limits::default()).expect("an untitled project");
    let mut h = app_on(session.clone());
    h.run_steps(4);
    (h, session)
}

/// A project saved in `folder` by another app, and the link to it that names its path.
fn foreign(folder: &Path) -> (PathBuf, Place) {
    saved_and_untitled(folder, "bench");
    let file = folder.join("projects/bench.wwt");
    let id = ProjectFile::read_id(&file).expect("a project");
    let path = file.to_str().map(str::to_owned);
    (file, Place { path, ..Place::of(id, "bench") })
}

/// Whether a project called `name` is open.
fn is_open(session: &TestSession, name: &str) -> bool {
    let open = block_on(session.served().session().list(&CallContext::local()));
    open.is_ok_and(|open| open.iter().any(|project| project.name.as_str() == name))
}

fn follow(h: &mut App, place: &Place) {
    h.state_mut().app_mut().open_link(&place.text());
}

/// Clicks the button `label` of the window on show.
fn click(h: &mut App, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(2);
}

#[test]
fn a_file_of_a_link_is_opened_only_after_the_person_agreed() {
    let (here, there) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("another"));
    let (file, place) = foreign(there.path());
    let (mut h, session) = started(here.path());

    follow(&mut h, &place);
    until(&mut h, "it asks", |h| h.query_by_label(AGREE_TITLE).is_some());
    let path = file.to_str().expect("text");
    assert!(h.query_by_label_contains(path).is_some(), "the whole path is shown");
    click(&mut h, DONT_OPEN);
    h.run_steps(FRAMES_MAX);
    assert!(h.query_by_label(AGREE_TITLE).is_none(), "answered");
    assert!(!is_open(&session, "bench"), "nothing was opened");

    follow(&mut h, &place);
    until(&mut h, "it asks again", |h| h.query_by_label(AGREE_TITLE).is_some());
    click(&mut h, OPEN_IT);
    until(&mut h, "the project opens", |_| is_open(&session, "bench"));
    assert!(h.query_by_label(MISSING_TITLE).is_none(), "it is there");
}

#[test]
fn a_project_opened_here_before_is_opened_without_a_question() {
    let here = tempfile::tempdir().expect("a folder");
    let (_, place) = foreign(here.path());
    let (mut h, session) = started(here.path());
    // its path is not needed: the project is known by its id
    follow(&mut h, &Place { path: None, ..place });
    until(&mut h, "the project opens", |_| is_open(&session, "bench"));
    assert!(h.query_by_label(AGREE_TITLE).is_none() && h.query_by_label(MISSING_TITLE).is_none());
}

#[test]
fn a_missing_project_is_named_and_the_link_goes_on_once_the_person_found_it() {
    let (here, there) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("another"));
    let (file, place) = foreign(there.path());
    let (mut h, session) = started(here.path());
    let picker = Arc::new(Answers::new(file));
    h.state_mut().app_mut().use_picker(picker.clone());

    follow(&mut h, &Place { path: None, ..place });
    until(&mut h, "it says so", |h| h.query_by_label(MISSING_TITLE).is_some());
    assert!(h.query_by_label_contains("into the project bench").is_some(), "which one");
    click(&mut h, FIND);
    until(&mut h, "the project found opens", |_| is_open(&session, "bench"));
    assert_eq!(picker.asked(), [sw_session_ui::PickKind::Project]);
    h.run_steps(FRAMES_MAX);
    assert!(h.query_by_label(MISSING_TITLE).is_none(), "the link found its project");
}

#[test]
fn a_file_that_is_another_project_or_on_a_server_is_never_opened() {
    let (here, there) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("another"));
    let (_, place) = foreign(there.path());
    let (mut h, session) = started(here.path());

    let server = Place {
        path: Some("//server/share/bench.wwt".to_owned()),
        ..place.clone()
    };
    follow(&mut h, &server);
    until(&mut h, "it is refused unasked", |h| h.query_by_label(MISSING_TITLE).is_some());
    assert!(h.query_by_label_contains("another computer").is_some(), "and says why");
    click(&mut h, DONT_OPEN);

    let mut other = place;
    other.project.0 = [9; 16];
    follow(&mut h, &other);
    until(&mut h, "it asks", |h| h.query_by_label(AGREE_TITLE).is_some());
    click(&mut h, OPEN_IT);
    until(&mut h, "it is the wrong one", |h| h.query_by_label(MISSING_TITLE).is_some());
    assert!(!is_open(&session, "bench"), "it was only looked at");
}

#[test]
fn a_link_is_typed_in_the_window_of_the_file_menu() {
    let here = tempfile::tempdir().expect("a folder");
    let (_, place) = foreign(here.path());
    let (mut h, session) = started(here.path());
    h.get_by_label("File").click();
    h.run_steps(2);
    h.get_by_label("Open link…").click();
    until(&mut h, "it asks for one", |h| h.query_by_label(TYPE_TITLE).is_some());
    assert!(h.get_by_role_and_label(Role::Button, OPEN_IT).accesskit_node().is_disabled(), "nothing is typed");
    h.get_by_role_and_label(Role::TextInput, LINK_FIELD).type_text(&place.text());
    h.run_steps(2);
    click(&mut h, OPEN_IT);
    until(&mut h, "the project opens", |_| is_open(&session, "bench"));
}

#[test]
fn a_link_waits_for_the_project_that_the_page_reads_from_its_server() {
    let (here, there) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("another"));
    let (file, place) = foreign(there.path());
    let (mut h, session) = started(here.path());
    let (give, given) = futures_channel::oneshot::channel::<PathBuf>();
    h.state_mut()
        .app_mut()
        .open_fetched(Box::pin(async move { given.await.map_err(|why| why.to_string()) }));
    h.state_mut().app_mut().open_link(&Place { path: None, ..place }.text());
    h.run_steps(FRAMES_MAX);
    assert!(h.query_by_label(MISSING_TITLE).is_none(), "the project is on its way");
    give.send(file).expect("the app waits for it");
    until(&mut h, "the project opens", |_| is_open(&session, "bench"));
    h.run_steps(FRAMES_MAX);
    assert!(h.query_by_label(MISSING_TITLE).is_none(), "the link found it");
}
