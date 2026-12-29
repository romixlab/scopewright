//! This PC and what is attached, over the real commands: copies both ways, and a folder shown and let go (DATA-8). And a file
//! of the project written to disk (DATA-2).

use crate::bench::api_in;
use crate::edit::{click, enter, is_off, page_of};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_commands::SettledTasks;
use sw_data_ui::{DataPanel, DataWish};
use sw_export_ui::SavePicker;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;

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
    click(&mut h, "Open");
    let lab = DataPlaceOwned::Attached(MaxLen::new("lab".to_owned()).expect("short"));
    let path = DataPathOwned(MaxLen::new("files/run.txt".to_owned()).expect("short"));
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Elsewhere(DataRefOwned { place: lab, path })));
    for label in ["Rename or move", "Write a note", "Remove"] {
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

/// Answers the save dialog with one path, or with none.
struct Answers(Option<PathBuf>);

impl SavePicker for Answers {
    fn save(&self, suggested: PathBuf, _label: String, _extension: String) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        assert_eq!(suggested, Path::new("run.txt"));
        let answer = self.0.clone();
        Box::pin(async move { Ok(answer) })
    }
}

#[test]
fn a_file_is_taken_out_to_where_the_person_says() {
    let (root, folder) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    let mut h = with_lab(root.path(), folder.path());
    click(&mut h, "run.txt, 3 B");
    copies(&mut h, "Put into the project");
    sw_export_ui::set_picker(&h.ctx, Arc::new(Answers(None)));
    copies(&mut h, "Take out");
    assert!(h.query_by_label("The file is written").is_none(), "the dialog was closed");
    let to = folder.path().join("out.txt");
    std::fs::write(&to, "what the person said may go").expect("written");
    sw_export_ui::set_picker(&h.ctx, Arc::new(Answers(Some(to.clone()))));
    copies(&mut h, "Take out");
    h.get_by_label("The file is written");
    assert_eq!(std::fs::read_to_string(&to).expect("written"), "one");
}

#[test]
fn what_this_pc_keeps_is_renamed_and_removed_after_a_question() {
    let (root, folder) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    let mut h = with_lab(root.path(), folder.path());
    click(&mut h, "run.txt, 3 B");
    copies(&mut h, "Put into the project");
    copies(&mut h, "Keep on this PC");
    click(&mut h, "This PC");
    click(&mut h, "run.txt, 3 B");
    click(&mut h, "Rename or move");
    enter(&mut h, "New name", ".old");
    click(&mut h, "Save");
    assert_eq!(h.state().picked(), Some("files/run.txt.old"));
    h.get_by_label("run.txt.old, 3 B");

    click(&mut h, "Remove");
    click(&mut h, "Cancel");
    assert_eq!(h.state().entries(), 1, "it asks first");
    click(&mut h, "Remove");
    click(&mut h, "Remove for good");
    assert_eq!(h.state().entries(), 0);
    click(&mut h, "This project");
    assert_eq!(h.state().entries(), 1, "the project keeps its own");
}
