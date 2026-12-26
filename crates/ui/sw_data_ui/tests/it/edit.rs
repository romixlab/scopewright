//! What a person changes at the page, over the real commands: a table and a note typed in, a name, a note, a removal.

use crate::bench::{PAGE, api_in, api_on};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_commands::SettledTasks;
use sw_data_ui::{Api, DataPanel};
use ve_basics::calls::im_promise::Manual;
use ww_si::Count;

/// The page of a new session, whose work has ended by the next frame.
fn page() -> Harness<'static, DataPanel> {
    let tasks = Arc::new(SettledTasks::new());
    let (api, manual) = api_on(tasks.clone());
    page_of(api, manual, tasks)
}

pub(crate) fn page_of(api: Api, manual: Manual, tasks: Arc<SettledTasks>) -> Harness<'static, DataPanel> {
    let mut h = sw_ui_testkit::settled_with(PAGE, (manual, tasks), DataPanel::ui, DataPanel::new(api));
    ve_theme::setup(&h.ctx);
    h.run_steps(6);
    h
}

pub(crate) fn click(h: &mut Harness<'_, DataPanel>, label: &str) {
    h.get_by_label(label).click();
    // a form's command, the change it makes and the read after it
    h.run_steps(16);
}

/// Types `text` at the end of the field `label`.
pub(crate) fn enter(h: &mut Harness<'_, DataPanel>, label: &str, text: &str) {
    // its caption has the same name and stands before it
    h.get_all_by_label(label).last().expect("the field").click();
    h.run_steps(2);
    h.key_press(egui::Key::End);
    h.event(egui::Event::Text(text.to_owned()));
    h.run_steps(4);
}

pub(crate) fn is_off(h: &Harness<'_, DataPanel>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// The table `gain` typed in: a load in A and a gain in dB, two rows.
fn with_table() -> Harness<'static, DataPanel> {
    let mut h = page();
    type_table(&mut h);
    click(&mut h, "Save");
    h
}

fn type_table(h: &mut Harness<'_, DataPanel>) {
    click(h, "Add a table");
    assert!(is_off(h, "Save"), "nothing is typed");
    enter(h, "Name of the table", "gain");
    enter(h, "Name of column 1", "load");
    enter(h, "Unit of column 1", "A");
    enter(h, "Name of column 2", "gain");
    enter(h, "Unit of column 2", "dB");
    enter(h, "Rows", "0.5;20\n1.5;18");
}

#[test]
fn a_table_typed_in_is_listed_and_picked() {
    let h = with_table();
    h.get_by_label("gain, 2 rows");
    assert_eq!(h.state().picked(), Some("data/gain"));
    h.get_by_label("18 to 20 dB");
    assert!(h.query_by_label("Save").is_none(), "the form is closed");
}

/// A table whose rows find no room leaves nothing behind, so the form is saved once there is room.
#[test]
fn a_table_refused_for_its_rows_can_be_saved_again() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let tasks = Arc::new(SettledTasks::new());
    let (api, manual, commands) = api_in(folder.path(), tasks.clone());
    let mut h = page_of(api, manual, tasks);
    type_table(&mut h);
    commands.answer_disk_left(Count::new(0));
    click(&mut h, "Save");
    h.get_by_label_contains("The drive would keep less than");
    assert_eq!(h.state().entries(), 0, "the table begun is gone");
    commands.answer_disk_left(Count::new(u64::MAX));
    click(&mut h, "Save");
    h.get_by_label("gain, 2 rows");
    assert!(h.query_by_label("Save").is_none(), "the form is closed");
}

#[test]
fn an_entry_moves_into_a_folder_and_keeps_the_pick() {
    let mut h = with_table();
    click(&mut h, "Rename or move");
    assert!(is_off(&h, "Save"), "the name is the one it has");
    enter(&mut h, "New name", "/first");
    click(&mut h, "Save");
    h.get_by_label("gain/first, 2 rows");
    assert!(h.query_by_label("gain, 2 rows").is_none());
    assert_eq!(h.state().picked(), Some("data/gain/first"));
}

#[test]
fn a_note_is_written_and_what_is_typed_is_not_lost() {
    let mut h = with_table();
    click(&mut h, "Write a note");
    enter(&mut h, "Note of the entry", "after the repair");
    click(&mut h, "Rename or move");
    h.get_by_label("Save or cancel what is typed here first");
    click(&mut h, "Save");
    assert!(h.query_by_label("Save").is_none());
    h.get_by_label("after the repair");
}

#[test]
fn an_entry_removed_leaves_the_list() {
    let mut h = with_table();
    click(&mut h, "Remove");
    assert_eq!(h.state().entries(), 0);
    h.get_by_label("Tables, 0");
}

#[test]
fn a_new_note_is_a_file_of_the_project() {
    let mut h = page();
    click(&mut h, "Add a note");
    enter(&mut h, "Name of the note", "first run");
    assert!(is_off(&h, "Save"), "it says nothing yet");
    enter(&mut h, "Text", "# First run");
    click(&mut h, "Save");
    h.get_by_label("first run.md, 11 B");
    h.get_by_label("Notes, 1");
    assert_eq!(h.state().picked(), Some("files/first run.md"));
}
