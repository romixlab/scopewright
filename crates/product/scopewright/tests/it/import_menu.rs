//! File, Import as it is built from the one list of importers (FILE-26): the app's own, those of a module while it is in use,
//! and the dialog that each opens. The readers run in place.

use crate::open::{Answers, drop_at, over_lanes, until};
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_reader_api::ReaderModuleDyn;
use eventfull_table_trial::{counts_file, readers};
use futures_lite::future::block_on;
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, ImporterEntryOwned};
use sw_data::import::Importer;
use sw_modules::{InUse, Listed, WaitingReaders};
use sw_session_ui::PickKind;
use wire_weaver::CallContext;

/// The part of its name in the menu that says the trial importer is one of a module.
const COUNTS: &str = "Counts, from ";

/// The app's own modules and the trial one.
fn with_trial() -> InUse {
    let trial = readers();
    let start = || -> Box<dyn ReaderModuleDyn> { Box::new(readers()) };
    let mut modules = InUse::own();
    modules
        .readers
        .push(Listed::own(trial.shape().expect("it describes itself"), trial.readers().readers, start));
    modules
}

/// The app with `modules` in use, whose dialogs answer `file`.
pub(crate) fn app_with(modules: InUse, file: PathBuf) -> (TestSession, Harness<'static, Settled>, Arc<Answers>) {
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_importer(Importer::in_place());
    session.commands().use_modules(modules);
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::new(file));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    (session, h, picker)
}

/// Opens File, Import.
fn open_menu(h: &mut Harness<'static, Settled>) {
    h.get_by_label("File").click();
    h.run_steps(4);
    h.get_by_label("Import").click();
    h.run_steps(4);
}

/// Closes the menus.
fn close_menu(h: &mut Harness<'static, Settled>) {
    h.key_press(egui::Key::Escape);
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
}

/// The top of the entry `label` in the window.
fn top(h: &Harness<'static, Settled>, label: &str) -> f32 {
    h.get_by_label(label).rect().top()
}

/// What `data.importers` lists.
fn listed(session: &TestSession) -> Vec<ImporterEntryOwned> {
    let page = block_on(session.served().data().importers(&CallContext::local(), None)).expect("they are listed");
    page.importers.into_inner()
}

#[test]
fn the_import_menu_lists_the_apps_own_importers_by_what_they_make() {
    let (session, mut h, _picker) = app_with(InUse::own(), PathBuf::new());
    open_menu(&mut h);
    let own = [
        "Any file…",
        "Audio…",
        "pcap…",
        "CAN log…",
        "MCAP…",
        "VCD…",
        "FST…",
        "GHW…",
        "sigrok…",
        "Saleae Logic 2…",
        "Raw samples…",
        "Data file…",
        "LabSpec spectrum…",
        "Picture…",
        "Note…",
        "Text…",
        "Robot or mesh…",
    ];
    let tops = own.map(|label| top(&h, label));
    assert!(tops.is_sorted(), "any file, tracks, tables, kept files, robots: {tops:?}");
    for label in own {
        assert!(!h.get_by_label(label).accesskit_node().is_disabled(), "{label}");
    }
    assert!(
        h.query_by_label("CSV…").is_none() && h.query_by_label("Device log…").is_none(),
        "nothing that is only ever off"
    );
    for importer in listed(&session) {
        let label = format!("{}…", importer.says_label.as_str());
        assert!(own.contains(&label.as_str()), "the API lists {label}");
    }
    assert_eq!(listed(&session).len(), own.len() - 2, "no importer reads any file, nor a robot");
}

#[test]
fn a_module_turned_on_adds_its_importer_and_turned_off_takes_it_away() {
    let (session, mut h, _picker) = app_with(InUse::own(), PathBuf::new());
    let is_listed = |h: &Harness<'static, Settled>| h.query_by_label_contains(COUNTS).is_some();
    let in_api =
        |session: &TestSession| listed(session).iter().any(|entry| entry.module.is_some() && entry.says_label.as_str() == "Counts");
    open_menu(&mut h);
    assert!(!is_listed(&h) && !in_api(&session));
    close_menu(&mut h);
    session.commands().use_modules(with_trial());
    h.run_steps(2);
    open_menu(&mut h);
    assert!(is_listed(&h) && in_api(&session), "without a restart");
    close_menu(&mut h);
    session.commands().use_modules(InUse::own());
    h.run_steps(2);
    open_menu(&mut h);
    assert!(!is_listed(&h) && !in_api(&session));
}

#[test]
fn a_module_that_waits_shows_its_importer_off_with_where_to_allow_it() {
    let mut modules = InUse::own();
    modules.waiting_readers.push(WaitingReaders {
        id: "org.example.counts".to_owned(),
        label: "Bench".to_owned(),
        version: "1.0.0".to_owned(),
        offers: readers().readers().readers,
    });
    let (_session, mut h, picker) = app_with(modules, PathBuf::new());
    open_menu(&mut h);
    let entry = h.get_by_label("Counts, from Bench…");
    assert!(entry.accesskit_node().is_disabled());
    assert!(h.query_by_label_contains("on the page Module programs").is_some(), "the reason stands under it");
    assert!(picker.asked().is_empty());
}

#[test]
fn the_importer_of_a_module_opens_the_dialog_with_its_files_and_reads_the_one_picked() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("run.cnt");
    std::fs::write(&file, counts_file(&[("curve", &[1, 2, 3])], &[])).expect("written");
    let (_session, mut h, picker) = app_with(with_trial(), file);
    open_menu(&mut h);
    h.get_by_label_contains(COUNTS).click();
    until(&mut h, "the dialog", |_| !picker.asked().is_empty());
    assert_eq!(picker.asked(), [PickKind::Importer]);
    let filters = picker.last().filters;
    assert!(filters[0].label.starts_with(COUNTS));
    assert_eq!((filters[0].endings.as_slice(), filters[1].label.as_str()), (&["cnt".to_owned()][..], "All files"));
    until(&mut h, "its window", |h| h.query_by_label("Import run.cnt").is_some());
}

/// A file that an importer takes is dropped on the timeline, where the session itself reads no such file.
#[test]
fn a_file_of_a_module_dropped_on_the_timeline_opens_its_import_window() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("run.cnt");
    std::fs::write(&file, counts_file(&[("curve", &[1, 2, 3])], &[])).expect("written");
    let (_session, mut h, _picker) = app_with(with_trial(), PathBuf::new());
    h.run_steps(4);
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, file);
    until(&mut h, "its window", |h| h.query_by_label("Import run.cnt").is_some());
}

/// A simulation may have thousands of signals, so a drop asks which scopes are taken in (FILE-38).
#[test]
fn a_simulation_dropped_on_the_timeline_lists_its_scopes() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("adder.vcd");
    std::fs::write(&file, include_bytes!("../../../../../fuzz/corpus/vcd/all")).expect("written");
    let (_session, mut h, _picker) = app_with(InUse::own(), PathBuf::new());
    h.run_steps(4);
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, file);
    until(&mut h, "its scopes", |h| h.query_by_label("Take in top.cpu").is_some());
    h.get_by_label("Add the signals").click();
    until(&mut h, "its window closed", |h| h.query_by_label("Take in top.cpu").is_none());
}

/// A capture of sigrok goes onto the timeline by itself, and the channels of it are lanes (FILE-39).
#[test]
fn a_capture_of_sigrok_dropped_on_the_timeline_is_taken_in() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("i2c.sr");
    std::fs::write(&file, include_bytes!("../../../../../fuzz/corpus/captures/session")).expect("written");
    let (_session, mut h, _picker) = app_with(InUse::own(), PathBuf::new());
    h.run_steps(4);
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, file);
    until(&mut h, "the curve of its analog channel", |h| h.query_all_by_label_contains("VCC").next().is_some());
}

/// Nobody but Logic 2 reads its own files, so a person is told which export works (FILE-39).
#[test]
fn a_file_of_logic_2_dropped_on_the_timeline_says_which_export_works() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("Session 0.sal");
    std::fs::write(&file, b"PK\x03\x04 and more").expect("written");
    let (_session, mut h, _picker) = app_with(InUse::own(), PathBuf::new());
    h.run_steps(4);
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, file);
    until(&mut h, "the way out", |h| {
        h.query_all_by_label_contains("with Binary or CSV as the format").next().is_some()
    });
}

/// A picture is no recording, so it goes to the import window, which says what becomes of it.
#[test]
fn a_picture_dropped_on_the_timeline_is_offered_to_be_kept() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("setup.png");
    std::fs::write(&file, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").expect("written");
    let (_session, mut h, _picker) = app_with(InUse::own(), PathBuf::new());
    h.run_steps(4);
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, file);
    until(&mut h, "its window", |h| h.query_by_label("Import setup.png").is_some());
    assert!(h.query_by_label_contains("The project keeps it as it is and shows it.").is_some());
    assert!(h.query_by_label_contains("No reader takes this file").is_none());
}

#[test]
fn an_importer_is_found_in_the_command_palette_too() {
    let (_session, mut h, picker) = app_with(with_trial(), PathBuf::from("/nowhere/run.cnt"));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run_steps(4);
    h.event(egui::Event::Text("+Counts".to_owned()));
    h.run_steps(4);
    h.key_press(egui::Key::Enter);
    until(&mut h, "the dialog", |_| !picker.asked().is_empty());
    assert_eq!(picker.asked(), [PickKind::Importer]);
}
