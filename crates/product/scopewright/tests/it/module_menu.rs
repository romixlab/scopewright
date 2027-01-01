//! The menu Tools, Modules: the entries that modules in use put there (DATA-25), and an entry of a lane that calls its module
//! (DATA-26). The readers run in place, and a call is answered by the test.

use crate::import_menu::app_with;
use crate::open::{drop_at, over_lanes, sound, until};
use crate::settled::TestSession;
use crate::ui::Settled;
use crate::ways_in::open_lane_menu;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_module_api::ShapeOwned;
use eventfull_reader_api::ReaderModuleDyn;
use eventfull_table_trial::{counts_file, readers};
use futures_lite::future::block_on;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_api::Scopewright as _;
use sw_api::sw_data_api::Data as _;
use sw_module_menus::made::{Effect, MODULE, PlaceOwned, TITLE, a_call, a_step, entry, with_calls, work};
use sw_module_menus::{CALL_IT, CALL_TITLE, DONT_CALL};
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

/// Chooses the entry "Do erase" of the made module in the menu of the lane, and waits for the question before the call.
fn choose_erase(h: &mut Harness<'static, Settled>) {
    // as the menu names it while it is folded
    let submenu = format!("{TITLE} ⏵");
    open_lane_menu(h, &submenu);
    for label in [submenu.as_str(), "Do erase"] {
        h.get_by_label(label).scroll_to_me();
        h.run_steps(8);
        h.get_by_label(label).click();
        h.run_steps(4);
    }
    until(h, "the question", |h| h.query_by_label(CALL_TITLE).is_some());
}

#[test]
fn an_entry_of_a_lane_calls_its_module_once_the_person_says_so_and_a_toast_says_what_came_of_it() {
    let dir = tempfile::tempdir().expect("a folder");
    let called = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&called);
    let lane = PlaceOwned::Lane { fits: vec![] };
    let modules = with_calls(dir.path(), vec![entry("erase", vec![lane], a_call("erase", Effect::Destructive))], move || {
        count.fetch_add(1, Ordering::SeqCst);
        "4 pages are erased.".to_owned()
    });
    let (_session, mut h, _picker) = app_with(modules, PathBuf::new());
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, sound(dir.path(), "tone.wav"));
    until(&mut h, "the lane", |h| h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none());
    h.run_steps(4);

    choose_erase(&mut h);
    assert!(h.query_all_by_label_contains(MODULE).next().is_some(), "the question names the module by its id");
    h.get_by_label(DONT_CALL).click();
    until(&mut h, "the question closed", |h| h.query_by_label(CALL_TITLE).is_none());
    h.run_steps(20);
    assert_eq!(called.load(Ordering::SeqCst), 0, "a no calls nothing");

    choose_erase(&mut h);
    assert_eq!(called.load(Ordering::SeqCst), 0, "nothing is called before the yes");
    h.get_by_label(CALL_IT).click();
    until(&mut h, "the toast", |h| h.query_all_by_label_contains("4 pages are erased.").next().is_some());
    h.run_steps(20);
    assert_eq!(called.load(Ordering::SeqCst), 1, "called once");
    assert!(h.query_by_label(CALL_TITLE).is_none(), "the question is answered");
}
