//! The menu Tools, Modules: the entries that modules in use put there (DATA-25). The readers run in place.

use crate::import_menu::app_with;
use crate::open::until;
use crate::settled::TestSession;
use crate::ui::Settled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_module_api::ShapeOwned;
use eventfull_reader_api::ReaderModuleDyn;
use eventfull_table_trial::{counts_file, readers};
use futures_lite::future::block_on;
use std::path::PathBuf;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::Data as _;
use sw_module_menus::made::{PlaceOwned, a_step, entry, work};
use sw_modules::{InUse, Listed};
use sw_session_ui::PickKind;
use wire_weaver::CallContext;

/// The app's own modules and the trial reader, with an entry that reads a file and one for a step it does not offer.
fn with_trial() -> InUse {
    let (trial, offers) = (readers(), readers().readers().readers);
    let runs = work(eventfull_reader_api::CONTRACT.id, &offers[0].id);
    let shape = ShapeOwned {
        label: "Bench".to_owned(),
        entries: vec![
            entry("read", vec![PlaceOwned::Modules], runs),
            entry("smooth", vec![PlaceOwned::Modules], a_step()),
        ],
        ..trial.shape().expect("it describes itself")
    };
    let mut modules = InUse::own();
    let start = || -> Box<dyn ReaderModuleDyn> { Box::new(readers()) };
    modules.readers.push(Listed::own(shape, offers, start));
    modules
}

/// Opens Tools, Modules and the submenu of the trial module.
fn open_menu(h: &mut Harness<'static, Settled>) {
    for label in ["Tools", "Modules"] {
        h.get_by_label(label).click();
        h.run_steps(4);
    }
    h.get_by_label_contains("Bench (").click();
    h.run_steps(4);
}

/// The labels that `data.module_entries` lists.
fn listed(session: &TestSession) -> Vec<String> {
    let page = block_on(session.served().data().module_entries(&CallContext::local(), None)).expect("they are listed");
    page.entries.iter().map(|entry| entry.says_label.as_str().to_owned()).collect()
}

#[test]
fn an_entry_that_reads_a_file_asks_for_it_as_the_import_menu_does() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("run.cnt");
    std::fs::write(&file, counts_file(&[("curve", &[1, 2, 3])], &[])).expect("written");
    let (session, mut h, picker) = app_with(with_trial(), file);
    open_menu(&mut h);
    assert_eq!(listed(&session), ["Do read", "Do smooth"], "the menu and the command list the same");
    assert!(h.get_by_label("Do smooth").accesskit_node().is_disabled());
    assert!(
        h.query_by_label_contains("its module does not offer what this entry runs").is_some(),
        "the reason stands under it"
    );
    h.get_by_label("Do read").click();
    until(&mut h, "the dialog", |_| !picker.asked().is_empty());
    assert_eq!(picker.asked(), [PickKind::Importer]);
    until(&mut h, "its window", |h| h.query_by_label("Import run.cnt").is_some());
}

#[test]
fn a_module_turned_off_while_its_menu_is_open_leaves_it() {
    let (session, mut h, picker) = app_with(with_trial(), PathBuf::new());
    open_menu(&mut h);
    session.commands().use_modules(InUse::own());
    h.run_steps(4);
    assert!(h.query_by_label("Do read").is_none() && h.query_by_label("Tools").is_none());
    assert!(listed(&session).is_empty() && picker.asked().is_empty());
}
