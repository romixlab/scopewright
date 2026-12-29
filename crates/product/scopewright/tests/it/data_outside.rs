//! Files dropped on the Data page and what is pasted there (DATA-1): one goes to its import window, several to one card, and
//! what is large is asked for.

use crate::open::{drop_at, until};
use crate::settled::TestSession;
use crate::ui::{Settled, app_started, layered};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use scopewright::pages::Page;
use scopewright::{Clipboard, Pasted};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_data::import::Importer;

const CSV: &[u8] = b"level;gain\n1,5;2\n2,5;3\n";
const KEEP_ALL: &str = "Keep all as they are";
const ADD: &str = "Add the table";

/// A clipboard that holds what it is made of, and the text its window told where there is one.
struct Holds(Pasted);

impl Clipboard for Holds {
    fn read(&self, text: Option<String>) -> Result<Pasted, String> {
        Ok(text.map_or_else(|| self.0.clone(), Pasted::Text))
    }
}

/// The app at its Data page, which reads files in place and asks above `ask_above` bytes.
fn page(ask_above: &str) -> Harness<'static, Settled> {
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_importer(Importer::in_place());
    let mut h = app_started(session, layered(&[("data.ask_above", ask_above)]));
    h.state_mut().app_mut().show_page(Page::Data);
    h.run_steps(4);
    h
}

fn write(dir: &Path, name: &str) -> PathBuf {
    let file = dir.join(name);
    std::fs::write(&file, CSV).expect("written");
    file
}

fn drop_on_page(h: &mut Harness<'static, Settled>, file: PathBuf) {
    let pos = h.get_all_by_label("Import").next().expect("in the bar").rect().center();
    drop_at(h, pos, file);
}

fn is_there(h: &Harness<'static, Settled>, label: &str) -> bool {
    h.query_by_label_contains(label).is_some()
}

fn is_on(h: &Harness<'static, Settled>, label: &str) -> bool {
    h.query_by_label(label).is_some_and(|button| !button.accesskit_node().is_disabled())
}

/// Clicks `label` once it is on and stands still: a window that grows with what was read moves its buttons.
pub(crate) fn press(h: &mut Harness<'static, Settled>, label: &str) {
    until(h, label, |h| is_on(h, label));
    let before = Cell::new(None);
    until(h, "it stands still", |h| {
        let now = h.query_by_label(label).map(|button| button.rect());
        now.is_some() && now == before.replace(now)
    });
    h.get_by_label(label).click();
}

/// Three files wait on the card: the first of them was dropped while the window of another was open.
fn three_wait(dir: &Path) -> Harness<'static, Settled> {
    let mut h = page("1000000");
    drop_on_page(&mut h, write(dir, "first.csv"));
    until(&mut h, "one file opens at once", |h| is_on(h, ADD));
    for name in ["a.csv", "b.csv", "c.csv"] {
        drop_on_page(&mut h, write(dir, name));
    }
    press(&mut h, "Cancel");
    until(&mut h, "the card", |h| is_on(h, KEEP_ALL));
    h.get_by_label("3 files wait to be taken in");
    h
}

#[test]
fn several_files_are_kept_with_one_answer() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = three_wait(dir.path());
    press(&mut h, KEEP_ALL);
    until(&mut h, "it is told", |h| is_there(h, "Took 3 files in, under files/"));
    until(&mut h, "they are listed", |h| is_there(h, "Files, 3"));
    assert!(!is_there(&h, "wait to be taken in"));
}

#[test]
fn several_files_are_looked_at_one_after_the_other_until_a_window_is_closed() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = three_wait(dir.path());
    press(&mut h, "Look at each");
    until(&mut h, "the first", |h| is_there(h, "Import a.csv") && is_on(h, ADD));
    press(&mut h, ADD);
    until(&mut h, "the second", |h| is_there(h, "Import b.csv") && is_on(h, ADD));
    press(&mut h, "Cancel");
    until(&mut h, "the card with the rest", |h| is_there(h, "1 file waits to be taken in"));
    press(&mut h, "Leave them out");
    until(&mut h, "none waits", |h| !is_there(h, "waits to be taken in"));
}

#[test]
fn several_files_are_taken_in_together() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = three_wait(dir.path());
    press(&mut h, "Import together");
    press(&mut h, "Add 3 files");
    until(&mut h, "it is told", |h| is_there(h, "Took 3 tables of 3 files in"));
    assert!(!is_there(&h, "wait to be taken in"));
}

#[test]
fn a_dropped_folder_opens_one_window_for_the_files_in_it() {
    let dir = tempfile::tempdir().expect("a folder");
    let folder = dir.path().join("runs");
    std::fs::create_dir_all(folder.join("older")).expect("made");
    write(&folder, "a.csv");
    write(&folder, "b.csv");
    write(&folder.join("older"), "c.csv");
    std::fs::write(folder.join("photo.xyz"), [0, 159, 146, 150]).expect("written");
    let mut h = page("1000000");
    drop_on_page(&mut h, folder);
    until(&mut h, "its files", |h| is_there(h, "Import 2 files") && is_on(h, "Add 2 files"));
    assert!(is_there(&h, "1 file of the folder left out") && is_there(&h, "1 folder in the folder left out"));
    press(&mut h, "Add 2 files");
    until(&mut h, "it is told", |h| is_there(h, "Took 2 tables of runs in"));
}

#[test]
fn a_file_that_is_gone_is_named_and_the_others_are_kept() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = three_wait(dir.path());
    std::fs::remove_file(dir.path().join("b.csv")).expect("removed");
    press(&mut h, KEEP_ALL);
    // the bar has the newest message, which is the one about the file that is gone
    until(&mut h, "it is told", |h| is_there(h, "b.csv was not taken in"));
    until(&mut h, "the others are listed", |h| is_there(h, "Files, 2"));
    assert!(is_there(&h, "a.csv, 23 B") && is_there(&h, "c.csv, 23 B"));
}

/// What is larger than the person is asked for shows its size first; Back leaves the window as it was.
#[test]
fn a_large_file_is_taken_in_once_the_person_says_so() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = page("6");
    drop_on_page(&mut h, write(dir.path(), "run.csv"));
    for answer in ["Back", "Take it in"] {
        until(&mut h, "the window", |h| is_on(h, ADD));
        press(&mut h, ADD);
        until(&mut h, "the question", |h| is_there(h, "Take run.csv in?"));
        press(&mut h, answer);
        h.run_steps(2);
    }
    until(&mut h, "it is told", |h| is_there(h, "Took run.csv in as data/run"));
}

#[test]
fn a_table_copied_elsewhere_is_pasted_into_the_import_window() {
    let mut h = page("1000000");
    h.state_mut().app_mut().use_clipboard(Arc::new(Holds(Pasted::Files(Vec::new()))));
    h.event(egui::Event::Paste("level\tgain\n1.5\t2\n".to_owned()));
    until(&mut h, "its first rows", |h| is_there(h, "gain"));
    assert!(!is_there(&h, "was not"), "nothing is refused");
}

/// The button pastes what the window tells nothing of: here a picture, then the files copied in a file manager.
#[test]
fn a_picture_and_copied_files_are_pasted_with_the_button() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut h = page("1000000");
    let picture = Pasted::Picture(b"\x89PNG\r\n\x1a\n".to_vec());
    h.state_mut().app_mut().use_clipboard(Arc::new(Holds(picture)));
    press(&mut h, "Paste");
    until(&mut h, "the picture can be kept", |h| is_on(h, "Add the file"));
    press(&mut h, "Add the file");
    until(&mut h, "it is told", |h| is_there(h, "Took pasted.png in as files/pasted.png"));
    let files = Pasted::Files(vec![write(dir.path(), "a.csv"), write(dir.path(), "b.csv")]);
    h.state_mut().app_mut().use_clipboard(Arc::new(Holds(files)));
    press(&mut h, "Paste");
    until(&mut h, "the card", |h| is_there(h, "2 files wait to be taken in"));
}
