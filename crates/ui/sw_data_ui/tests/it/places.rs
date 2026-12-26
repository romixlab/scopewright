//! This PC and what is attached, over the real commands: copies both ways, and a folder shown and let go (DATA-8).

use crate::bench::api_in;
use crate::edit::{click, enter, is_off, page_of};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::path::Path;
use std::sync::Arc;
use sw_commands::SettledTasks;
use sw_data_ui::DataPanel;

/// The page of a project saved in `folder`.
fn page_in(folder: &Path) -> Harness<'static, DataPanel> {
    let tasks = Arc::new(SettledTasks::new());
    let (api, manual, _commands) = api_in(folder, tasks.clone());
    page_of(api, manual, tasks)
}

/// Clicks what starts a copy, and lets the copy end and be looked at.
fn copies(h: &mut Harness<'_, DataPanel>, label: &str) {
    click(h, label);
    h.run_steps(24);
}

/// The page with `folder`, which holds run.txt, attached as "lab" and shown.
fn with_lab(root: &Path, folder: &Path) -> Harness<'static, DataPanel> {
    std::fs::write(folder.join("run.txt"), "one").expect("written");
    let mut h = page_in(root);
    click(&mut h, "Attach a place");
    assert!(is_off(&h, "Attach"), "nothing is typed");
    enter(&mut h, "Name of the place", "lab");
    enter(&mut h, "Folder or project file", folder.to_str().expect("a plain path"));
    click(&mut h, "Attach");
    h
}

#[test]
fn a_folder_attached_is_shown_to_read_and_let_go() {
    let (root, folder) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    let mut h = with_lab(root.path(), folder.path());
    h.get_by_label("lab");
    click(&mut h, "run.txt, 3 B");
    for label in ["Open", "Rename or move", "Write a note", "Remove"] {
        assert!(is_off(&h, label), "{label} is on");
    }
    copies(&mut h, "Put into the project");
    assert_eq!(h.state().picked(), Some("files/run.txt"));
    h.get_by_label("run.txt, 3 B");
    assert!(!is_off(&h, "Remove"), "the copy is the project's");
    assert!(is_off(&h, "Put into the project"));

    assert!(is_off(&h, "Let go"), "the project is shown");
    click(&mut h, "lab");
    click(&mut h, "Let go");
    assert!(h.query_by_label("lab").is_none());
    assert_eq!(h.state().entries(), 1, "the project is shown again");
    assert!(folder.path().join("run.txt").exists());
}

#[test]
fn an_entry_kept_on_this_pc_is_replaced_only_after_a_question() {
    let (root, folder) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    let mut h = with_lab(root.path(), folder.path());
    click(&mut h, "run.txt, 3 B");
    copies(&mut h, "Put into the project");
    copies(&mut h, "Keep on this PC");
    h.get_by_label("This PC keeps it now, for every project");
    copies(&mut h, "Keep on this PC");
    h.get_by_label("This PC has one of that name");
    copies(&mut h, "Replace");
    h.get_by_label("This PC keeps it now, for every project");

    click(&mut h, "This PC");
    assert_eq!(h.state().entries(), 1);
    click(&mut h, "run.txt, 3 B");
    assert!(is_off(&h, "Keep on this PC"));
    copies(&mut h, "Put into the project");
    h.get_by_label("The project has one of that name");
    click(&mut h, "Cancel");
    assert!(h.query_by_label("The project has one of that name").is_none());
}

/// A path that is no folder is refused in the form, which keeps what is typed.
#[test]
fn a_path_that_leads_nowhere_is_not_attached() {
    let root = tempfile::tempdir().expect("a folder");
    let mut h = page_in(root.path());
    click(&mut h, "Attach a place");
    enter(&mut h, "Name of the place", "stick");
    enter(&mut h, "Folder or project file", root.path().join("none").to_str().expect("a plain path"));
    click(&mut h, "Attach");
    assert!(h.query_by_label("stick").is_none(), "no such place");
    assert!(!is_off(&h, "Attach"), "it can be corrected and tried again");
}
