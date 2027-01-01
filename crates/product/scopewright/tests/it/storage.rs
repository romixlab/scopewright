//! The page Storage of the Settings window (FILE-24): the files taken off the timeline, their size, and their deletion.

use crate::analysis::ended;
use crate::keep::{texts, until};
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{FilePathOwned, JobStateOwned, Project as _, ProjectPathOwned, Session as _, Tapes as _};
use sw_commands::Limits;
use sw_sound_testkit::Clip;
use wire_weaver::CallContext;
use wire_weaver::ww_api::prelude::MaxLen;

const DELETE: &str = "Delete them for good…";

fn text<const MAX: usize>(path: &Path) -> MaxLen<String, MAX> {
    MaxLen::new(path.to_str().expect("text").to_owned()).expect("short")
}

/// `samples` numbers of 16 bits that no codec makes small.
fn noise(samples: usize) -> Vec<i64> {
    let mut state = 1_u32;
    let next = |_| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        i64::from(state >> 16) - 32_768
    };
    (0..samples).map(next).collect()
}

/// Imports a sound of `samples` samples as `name` and removes it from the timeline.
fn taken_off(session: &TestSession, dir: &Path, (name, samples): (&str, usize)) {
    let (served, cx) = (session.served(), CallContext::local());
    let area = served.session();
    let tapes = area.tapes();
    let file = dir.join(name);
    Clip { rate: 48_000, bytes: 2 }.wav(&file, &noise(samples)).expect("written");
    let opened = block_on(tapes.open_sound(&cx, FilePathOwned(text(&file)), None, false)).expect("opened");
    assert_eq!(ended(session, opened.job), JobStateOwned::Done);
    block_on(tapes.remove_file_run(&cx, opened.run)).expect("removed");
}

fn on_disk(root: &Path) -> TestSession {
    // the readouts of the disk and of time stay the same for the picture
    TestSession::on_files("roman", [1; 16], root.to_owned(), Limits::default()).expect("an untitled project")
}

fn is_off(h: &Harness<'static, Settled>) -> bool {
    h.get_by_label(DELETE).accesskit_node().is_disabled()
}

/// A project at `file` under `root` with a sound file for each of `clips` taken off its timeline, opened again.
fn opened_again(root: &Path, file: &Path, clips: &[(&str, usize)]) -> TestSession {
    let cx = CallContext::local();
    let made = on_disk(root);
    for clip in clips {
        taken_off(&made, root, *clip);
    }
    block_on(made.served().session().project().save_as(&cx, ProjectPathOwned(text(file)))).expect("saved");
    // a job of it may still hold the file when it is only dropped
    made.commands().quit();
    drop(made);
    let session = on_disk(root);
    block_on(session.served().session().open(&cx, ProjectPathOwned(text(file)))).expect("opened");
    session
}

/// The bar's readout of the size opens the page; the button asks once and says what is lost, and Cancel keeps all.
#[test]
fn the_page_names_the_files_and_deletes_them_after_one_question() {
    let root = tempfile::tempdir().expect("scratch");
    let file = root.path().join("bench.wwt");
    let session = opened_again(root.path(), &file, &[("door.wav", 96_000), ("rain on the roof.wav", 480_000)]);
    let mut h = app_on(session);
    h.set_size(egui::vec2(1100.0, 760.0));
    until(&mut h, "the size", |h| h.query_by_label_contains("Saved ").is_some());
    h.run_steps(4);
    h.get_by_label_contains("Saved ").click();
    until(&mut h, "the files", |h| h.query_by_label("rain on the roof.wav").is_some());
    h.get_by_label("door.wav");
    until(&mut h, "what it frees", |h| h.query_by_label_contains(". Deleting them frees at least ").is_some());
    until(&mut h, "the button", |h| !is_off(h));
    h.run_steps(4);
    crate::picture::picture(&mut h, "storage_page");
    h.get_by_label(DELETE).click();
    h.run_steps(4);
    h.get_by_label_contains("Their undo is lost");
    crate::picture::picture(&mut h, "storage_page_asks");
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    let size = sw_project_file::bytes(&file);
    h.get_by_label(DELETE).click();
    h.run_steps(4);
    h.get_by_label("Delete for good").click();
    until(&mut h, "the answer", |h| h.query_by_label_contains("Deleted 2 files: the project is ").is_some());
    until(&mut h, "none left", |h| h.query_by_label_contains("No files lie there.").is_some());
    assert!(sw_project_file::bytes(&file) + 500_000 < size, "smaller on the disk");
    assert!(is_off(&h), "{}", texts(&h));
    h.get_by_label_contains("no file was taken off the timeline");
}

/// Files past the first few are under a fold that says how many and how much.
#[test]
fn many_files_are_folded() {
    let root = tempfile::tempdir().expect("scratch");
    let session = on_disk(root.path());
    for n in 0..10 {
        taken_off(&session, root.path(), (&format!("clip {n}.wav"), 10_000 * (20 - n)));
    }
    let mut h = app_on(session);
    h.set_size(egui::vec2(1100.0, 900.0));
    h.state_mut().app_mut().open_settings("storage");
    until(&mut h, "the files", |h| h.query_by_label("clip 0.wav").is_some());
    assert!(is_off(&h), "nothing to write without a file");
    h.get_by_label_contains("the project has no file yet: save it first");
    assert!(h.query_by_label("clip 9.wav").is_none(), "folded");
    h.get_by_label_contains("2 smaller files, ").click();
    until(&mut h, "the rest", |h| h.query_by_label("clip 9.wav").is_some());
}
