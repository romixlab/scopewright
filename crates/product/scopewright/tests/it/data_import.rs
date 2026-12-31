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
use sw_api::sw_session_api::{History as _, Session as _};
use sw_data::import::Importer;
use sw_modules::{InUse, Listed};
use sw_session_ui::PickKind;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Index;

const ADD: &str = "Add the table";

/// The app, whose readers are its own and the trial one, with `bytes` as the file `name` picked from the File menu.
fn picked(dir: &Path, file: (&str, &[u8])) -> (TestSession, Harness<'static, Settled>) {
    all_picked(dir, &[file])
}

/// As [picked], with all of `files` picked in one dialog.
fn all_picked(dir: &Path, files: &[(&str, &[u8])]) -> (TestSession, Harness<'static, Settled>) {
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_importer(Importer::in_place());
    let trial = readers();
    let start = || -> Box<dyn ReaderModuleDyn> { Box::new(readers()) };
    let mut modules = InUse::own();
    modules
        .readers
        .push(Listed::own(trial.shape().expect("it describes itself"), trial.readers().readers, start));
    session.commands().use_modules(modules);
    let write = |(name, bytes): &(&str, &[u8])| {
        let file = dir.join(name);
        std::fs::write(&file, bytes).expect("written");
        file
    };
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::several(files.iter().map(write).collect()));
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
    until(&mut h, "it opens beside the list", |h| h.query_by_label("Chart and rows").is_some());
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
fn many_files_picked_at_once_are_taken_in_through_one_window() {
    let dir = tempfile::tempdir().expect("a folder");
    let (a, b) = (counts_file(&[("curve", &[1, 2])], &[]), counts_file(&[("curve", &[3, 4, 5])], &[]));
    let (session, mut h) = all_picked(dir.path(), &[("a.cnt", &a), ("b.cnt", &b)]);
    until(&mut h, "both are looked at", |h| !is_off(h, "Add 2 files"));
    h.get_by_label("Import 2 files");
    h.get_by_label("Add 2 files").click();
    until(&mut h, "it is told", |h| h.query_by_label_contains("Took 2 tables of 2 files in").is_some());
    assert!(h.query_by_label("Import 2 files").is_none(), "the window is gone");
    assert_eq!((rows(&session, "data/a"), rows(&session, "data/b")), (Some(2), Some(3)));
}

#[test]
fn a_file_of_many_that_fails_stops_no_other_and_is_named() {
    let dir = tempfile::tempdir().expect("a folder");
    let good = counts_file(&[("curve", &[1, 2])], &[]);
    let cut = &good[..good.len() - 1];
    let (session, mut h) = all_picked(dir.path(), &[("a.cnt", &good), ("cut.cnt", cut)]);
    until(&mut h, "both are looked at", |h| !is_off(h, "Add 1 of 2 files"));
    assert!(h.query_all_by_label_contains("It can't be read").next().is_some(), "with the reason");
    h.get_by_label("Add 1 of 2 files").click();
    until(&mut h, "it is told", |h| h.query_by_label_contains("Took 2 files in as data/a").is_some());
    assert_eq!((rows(&session, "data/a"), rows(&session, "data/cut")), (Some(2), None));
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

/// Import a file on the empty timeline takes sounds and tables from one dialog, and each goes to the import that reads it.
#[test]
fn a_sound_and_tables_picked_on_the_empty_timeline_go_each_to_their_own_import() {
    let dir = tempfile::tempdir().expect("a folder");
    let table = |name: &str| {
        let file = dir.path().join(name);
        std::fs::write(&file, b"level;gain\n1,5;2\n").expect("written");
        file
    };
    let files = vec![table("a.csv"), crate::open::sound(dir.path(), "track.wav"), table("b.csv")];
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_importer(Importer::in_place());
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::several(files));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.get_by_label("Import a file").click();
    let opened = |h: &Harness<'static, Settled>| h.query_by_label_contains("Opened track.wav").is_some();
    until(&mut h, "the sound opens", opened);
    assert_eq!(picker.asked(), [PickKind::Any]);
    assert_eq!(crate::open::starts(&session).len(), 1, "the sound alone is a track");
    until(&mut h, "the tables have one window", |h| h.query_by_label("Import 2 files").is_some());
    until(&mut h, "both are looked at", |h| !is_off(h, "Add 2 files"));
    h.get_by_label("Add 2 files").click();
    until(&mut h, "it is told", |h| h.query_by_label_contains("Took 2 tables of 2 files in").is_some());
    assert_eq!((rows(&session, "data/a"), rows(&session, "data/b")), (Some(1), Some(1)));
}

/// Whether a label of the window holds `part`.
fn says(h: &Harness<'static, Settled>, part: &str) -> bool {
    h.query_all_by_label_contains(part).next().is_some()
}

/// Samples without a header (FILE-23): the settings say what they are, the window what comes of it, and the sound goes on
/// the timeline as one step of the history.
#[test]
fn raw_samples_are_taken_in_as_a_sound_by_their_settings() {
    let dir = tempfile::tempdir().expect("a folder");
    let samples: Vec<u8> = (0..48_000_i32).flat_map(|k| i16::try_from(k % 2_000 * 10).expect("small").to_le_bytes()).collect();
    let (session, mut h) = picked(dir.path(), ("tone.raw", &samples));
    until(&mut h, "it is looked at as one channel", |h| says(h, "1 s, 48000 Hz, 1 channel, 16-bit"));
    assert!(says(&h, "The file is a sound"));
    let channels = |h: &mut Harness<'static, Settled>| h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Channels").focus();
    channels(&mut h);
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.event(egui::Event::Text("2".to_owned()));
    until(&mut h, "it is looked at as two", |h| says(h, "0.5 s, 48000 Hz, 2 channels, 16-bit"));
    until(&mut h, "it can be added", |h| !is_off(h, "Add the sound"));
    // the window grew with what was found, and its buttons move with it
    h.run_steps(2);
    h.get_by_label("Add the sound").click();
    until(&mut h, "it is told", |h| says(h, "Opened tone.raw"));
    assert!(h.query_by_label("Import tone.raw").is_none(), "the window is gone");
    assert_eq!(crate::open::starts(&session).len(), 1, "a track of the timeline");
    let history = |redo: bool| {
        let cx = CallContext::local();
        let app = session.served().session();
        let history = app.history();
        let done = if redo {
            block_on(history.redo(&cx))
        } else {
            block_on(history.undo(&cx))
        };
        done.expect("it is done");
        crate::open::starts(&session).len()
    };
    assert_eq!((history(false), history(true)), (0, 1), "one step of the history");
}

/// A sound among many files picked as data is not taken in with their tables, and the window says how it is.
#[test]
fn a_sound_among_many_data_files_is_named_with_what_to_do() {
    let dir = tempfile::tempdir().expect("a folder");
    let sound = std::fs::read(crate::open::sound(dir.path(), "made.wav")).expect("read");
    let table = counts_file(&[("curve", &[1, 2])], &[]);
    let (session, mut h) = all_picked(dir.path(), &[("a.cnt", &table), ("take.wav", &sound)]);
    until(&mut h, "both are looked at", |h| !is_off(h, "Add 1 of 2 files"));
    assert!(says(&h, "Import it on its own"));
    h.get_by_label("Add 1 of 2 files").click();
    until(&mut h, "it is told", |h| says(h, "in as data/a"));
    assert_eq!(rows(&session, "data/a"), Some(2));
    assert!(crate::open::starts(&session).is_empty(), "no sound came");
}
