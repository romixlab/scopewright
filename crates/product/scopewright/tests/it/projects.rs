//! The File menu's project commands (PLAT-8): Save as… asks the save dialog for a name and a folder, and saves
//! there.

use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use std::sync::Arc;
use sw_commands::Limits;

use scopewright::session::Session;

use crate::keep::{until, with_data};
use crate::open::Answers;
use crate::ui::app_on;

/// Ctrl+Shift+S is File, Save as…: the dialog is offered the suggested free name in the projects folder, and the
/// session is saved to the path it answers, outside that folder as well.
#[test]
fn save_as_asks_the_dialog_for_a_path_and_saves_there() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let elsewhere = tempfile::tempdir().expect("another folder");
    let session = Session::on_files("roman", [1; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    with_data(&session);
    let mut h = app_on(session);
    let chosen = elsewhere.path().join("bench.wwt");
    let picker = Arc::new(Answers::new(chosen.clone()));
    h.state_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    until(&mut h, "the save reports", |h| h.query_by_label_contains("Saved as").is_some());
    assert!(chosen.exists(), "the project is where the dialog said");
    let [suggested] = picker.suggested().try_into().expect("one dialog");
    assert!(suggested.starts_with(root.path().join("projects")), "the dialog starts in the projects folder: {suggested:?}");
    assert_eq!(suggested.extension().and_then(|e| e.to_str()), Some("wwt"));
}

/// A dialog closed without a pick saves nothing.
#[test]
fn closing_the_save_dialog_saves_nothing() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = Session::on_files("roman", [1; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    with_data(&session);
    let mut h = app_on(session);
    let picker = Arc::new(Answers::several(Vec::new()));
    h.state_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    until(&mut h, "the dialog is asked", |_| !picker.suggested().is_empty());
    h.run_steps(10);
    assert!(h.query_by_label_contains("Saved as").is_none(), "no save");
    assert!(!root.path().join("projects").read_dir().is_ok_and(|mut dir| dir.next().is_some()), "no project file");
}
