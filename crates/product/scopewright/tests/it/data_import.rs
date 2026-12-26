//! A file taken into the project's data from the File menu (DATA-6, DATA-15): the dialog, the window that fits the file, and
//! the tables in the project. The readers run in place.

use crate::open::{Answers, until};
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_reader_api::ReaderModuleDyn;
use eventfull_table_trial::{counts_file, readers};
use futures_lite::future::block_on;
use scopewright::pages::Page;
use std::path::Path;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{Data as _, RowPick, RowQueryOwned};
use sw_data::import::Importer;
use sw_modules::{InUse, Listed};
use sw_session_ui::PickKind;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Index;

const ADD: &str = "Add the table";

/// The app, whose readers are its own and the trial one, with `bytes` as the file `name` picked from the File menu.
fn picked(dir: &Path, (name, bytes): (&str, &[u8])) -> (TestSession, Harness<'static, Settled>) {
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_importer(Importer::in_place());
    let trial = readers();
    let start = || -> Box<dyn ReaderModuleDyn> { Box::new(readers()) };
    let mut modules = InUse::own();
    modules
        .readers
        .push(Listed::own(trial.shape().expect("it describes itself"), trial.readers().readers, start));
    session.commands().use_modules(modules);
    let file = dir.join(name);
    std::fs::write(&file, bytes).expect("written");
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::new(file));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    pick(&mut h);
    until(&mut h, "the dialog", |_| !picker.asked().is_empty());
    assert_eq!(picker.asked(), [PickKind::Data]);
    (session, h)
}

/// Runs File, Import, Data file… from the command palette.
fn pick(h: &mut Harness<'static, Settled>) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run_steps(4);
    h.event(egui::Event::Text("Data file".to_owned()));
    h.run_steps(4);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
}

fn is_off(h: &Harness<'static, Settled>, label: &str) -> bool {
    h.query_by_label(label).is_none_or(|button| button.accesskit_node().is_disabled())
}

fn rows(session: &TestSession, path: &str) -> Option<usize> {
    let path = DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path"));
    let query = RowQueryOwned {
        at: DataRefOwned { place: DataPlaceOwned::Project, path },
        columns: MaxLen::default(),
        from: Index::new(0),
        to: None,
        pick: RowPick::Every,
    };
    let page = block_on(session.served().data().rows(&CallContext::local(), query));
    page.ok().map(|page| page.rows.len())
}

#[test]
fn a_text_picked_in_the_file_menu_becomes_a_table_of_the_project() {
    let dir = tempfile::tempdir().expect("a folder");
    let (session, mut h) = picked(dir.path(), ("run.csv", b"level;gain\n1,5;2\n2,5;3\n"));
    until(&mut h, "the first rows are read", |h| !is_off(h, ADD));
    h.get_by_label("Import run.csv");
    h.get_by_label(ADD).click();
    until(&mut h, "it is told", |h| h.query_by_label_contains("Took run.csv in as data/run").is_some());
    assert!(h.query_by_label("Import run.csv").is_none(), "the window is gone");
    assert_eq!(rows(&session, "data/run"), Some(2));
    h.state_mut().app_mut().show_page(Page::Data);
    until(&mut h, "the Data page lists the table", |h| h.query_by_label("run, 2 rows").is_some());
    let is_picked = |h: &Harness<'static, Settled>| h.query_by_label("Pick an entry to see where it came from").is_none();
    until(&mut h, "it is picked", is_picked);
    h.get_by_label("Open").click();
    until(&mut h, "it opens beside the list", |h| h.query_by_label("Fold the rows").is_some());
    h.get_by_label("run, 2 rows");
}

#[test]
fn the_tables_of_a_file_another_reader_takes_are_taken_in_from_its_window() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = counts_file(&[("long", &[1, 2, 3, 4]), ("short", &[7, 8, 9])], &[]);
    let (session, mut h) = picked(dir.path(), ("run.cnt", &file));
    until(&mut h, "the file is looked at", |h| !is_off(h, "Add 2 tables"));
    h.get_by_label("Add 2 tables").click();
    until(&mut h, "it is told", |h| h.query_by_label_contains("Took 2 tables of run.cnt in").is_some());
    let entries = |path: &str| rows(&session, path);
    assert_eq!((entries("data/run/long"), entries("data/run/short")), (Some(4), Some(3)));
}

#[test]
fn a_window_that_is_closed_takes_nothing_in_and_leaves_room_for_the_next() {
    let dir = tempfile::tempdir().expect("a folder");
    let (session, mut h) = picked(dir.path(), ("run.csv", b"level;gain\n1,5;2\n"));
    until(&mut h, "the first rows are read", |h| !is_off(h, ADD));
    h.get_by_label("Cancel").click();
    until(&mut h, "the window is gone", |h| h.query_by_label("Import run.csv").is_none());
    assert_eq!(rows(&session, "data/run"), None);
    pick(&mut h);
    until(&mut h, "it opens again", |h| h.query_by_label("Import run.csv").is_some());
}

#[test]
fn a_file_that_does_not_open_is_told() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session);
    h.state_mut().app_mut().use_picker(Arc::new(Answers::new(dir.path().join("gone.csv"))));
    h.run_steps(2);
    pick(&mut h);
    until(&mut h, "it is told", |h| h.query_by_label_contains("gone.csv was not opened").is_some());
}

/// Keep a file on the Data page asks for any file, and its window offers first to keep it as it is.
#[test]
fn a_file_picked_on_the_data_page_is_kept_as_it_is() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("run.csv");
    std::fs::write(&file, b"level;gain\n1,5;2\n").expect("written");
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_importer(Importer::in_place());
    let mut h = app_on(session);
    let picker = Arc::new(Answers::new(file));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.state_mut().app_mut().show_page(Page::Data);
    until(&mut h, "the page is there", |h| h.query_all_by_label("Keep a file").next().is_some());
    h.get_all_by_label("Keep a file").next().expect("in the bar").click();
    until(&mut h, "the dialog", |_| !picker.asked().is_empty());
    assert_eq!(picker.asked(), [PickKind::File]);
    until(&mut h, "it can be added", |h| !is_off(h, "Add the file"));
    h.get_by_label("Add the file").click();
    until(&mut h, "it is told", |h| h.query_by_label_contains("Took run.csv in as files/run.csv").is_some());
}
