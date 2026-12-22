//! A project kept as a folder of piece files, as Scopewright 0.28 and earlier saved one, made one project file at its first
//! save (PLAT-54).

use crate::Bench;
use crate::project::at;
use crate::session::cycle;
use std::path::Path;
use sw_api::Scopewright as _;
use sw_capture::eventfull_store::{ProjectFile, ProjectLayout, ProjectOptions};
use sw_capture::{Actor, ActorId};
use sw_session_api::{Project as _, Session as _, Tapes as _};

/// Pieces the folder project of [opened] holds: an act in each.
const PIECES: usize = 2;

/// Creates an empty project kept as a folder of pieces at `folder`, as Scopewright 0.28 and earlier made them.
pub(crate) fn folder_project(folder: &Path) {
    let mut options = ProjectOptions::new(Actor { id: ActorId(0), session: 0 }, "scopewright");
    options.layout = ProjectLayout::Pieces;
    ProjectFile::create(folder, options).expect("a folder project");
}

/// The entries of the folder `dir`, by name.
fn names(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = entries.map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// A folder project with an act in each of its [PIECES] pieces, opened in the bench's session.
async fn opened(bench: &Bench, folder: &Path) {
    folder_project(folder);
    bench.served.session().open(&Bench::person(), at(folder)).await.expect("opened");
    for piece in 0..PIECES {
        if piece > 0 {
            bench.commands.captures().store().project().cut().expect("a cut");
        }
        cycle(bench).await;
    }
    assert!(folder.is_dir(), "still a folder of pieces");
    assert_eq!(names(folder).len(), PIECES, "{:?}", names(folder));
}

#[tokio::test(start_paused = true)]
async fn a_folder_project_saves_as_one_file_under_its_name() {
    let bench = Bench::on_files();
    let folder = bench.root.path().join("projects").join("old.wwt");
    std::fs::create_dir_all(folder.parent().expect("the projects folder")).expect("made");
    opened(&bench, &folder).await;
    let session = bench.served.session();
    let cx = Bench::person();

    session.project().save(&cx).await.expect("saved");
    assert!(folder.is_file(), "one project file under its name");
    assert_eq!(names(&bench.root.path().join("projects")), ["old.wwt"], "nothing left beside it");
    let trash = bench.root.path().join("trash");
    assert_eq!(names(&trash), ["old.wwt.pieces"], "the folder in the trash");
    let trashed = names(&trash.join("old.wwt.pieces"));
    assert!(trashed.len() >= PIECES, "whole, with the piece the save wrote: {trashed:?}");
    assert_eq!(bench.acts().await.len(), PIECES, "every act reads on from the file");

    cycle(&bench).await;
    session.project().save(&cx).await.expect("saved again");
    session.project().close(&cx).await.expect("closed");
    session.open(&cx, at(&folder)).await.expect("opened again");
    assert_eq!(bench.acts().await.len(), PIECES + 1, "the file goes on");
}

#[tokio::test(start_paused = true)]
async fn a_folder_project_saved_under_a_new_name_leaves_one_file_under_its_own() {
    let bench = Bench::on_files();
    let folder = bench.root.path().join("old.wwt");
    opened(&bench, &folder).await;
    let session = bench.served.session();
    let cx = Bench::person();

    let new = bench.root.path().join("new.wwt");
    session.project().save_as(&cx, at(&new)).await.expect("saved as");
    assert!(new.is_file() && folder.is_file(), "the copy and the joined project are files");
    assert_eq!(names(&bench.root.path().join("trash")), ["old.wwt.pieces"], "the folder in the trash");
    let current = session.current(&cx).await.expect("the one session");
    assert_eq!(current.path, Some(at(&new)), "the session goes on in the copy");
    assert_eq!(bench.acts().await.len(), PIECES, "every act read from the copy");
}

/// The setting naming a real project kept as a folder of pieces, which [a_real_folder_project_joins_and_reads_the_same]
/// copies and joins: private data, outside the repository.
const REAL_FOLDER_PROJECT: &str = "SCOPEWRIGHT_FOLDER_PROJECT";

/// The most memory the process of [a_real_folder_project_joins_and_reads_the_same] may take at its peak: the join
/// copies piece by piece, so a project of any size stays under it.
const PEAK_BYTES_MAX: u64 = 1 << 30;

/// Every track's digest of every run of the session's project.
fn digests(bench: &Bench) -> std::collections::BTreeMap<String, String> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("a snapshot");
    let mut digests = std::collections::BTreeMap::new();
    for run in snapshot.closed.iter().chain(snapshot.runs.keys()) {
        for def in store.described(*run).expect("described").tracks.values() {
            let track = sw_capture::eventfull_store::describe::track_def_id(def);
            let digest = store.track_digest(*run, track).expect("a digest");
            digests.insert(format!("{run:?}/{track:?}"), format!("{digest:?}"));
        }
    }
    digests
}

/// Copies the folder `from` to the new folder `to`, file by file.
fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir(to).expect("the copy's folder");
    for entry in std::fs::read_dir(from).expect("the folder reads") {
        let entry = entry.expect("an entry");
        std::fs::copy(entry.path(), to.join(entry.file_name())).expect("a piece copied");
    }
}

/// Runs where the setting names a project; `TMPDIR` on a disk holds a copy of it and the joined file.
#[tokio::test(start_paused = true)]
#[ignore = "needs SCOPEWRIGHT_FOLDER_PROJECT: a real folder project, private data"]
async fn a_real_folder_project_joins_and_reads_the_same() {
    let real = std::env::var_os(REAL_FOLDER_PROJECT).unwrap_or_else(|| panic!("{REAL_FOLDER_PROJECT} names no project"));
    let bench = Bench::on_files();
    let folder = bench.root.path().join("real.wwt");
    copy_folder(Path::new(&real), &folder);
    let session = bench.served.session();
    let cx = Bench::person();
    session.open(&cx, at(&folder)).await.expect("opened");
    let tapes = session.tapes().list(&cx).await.expect("the tapes").into_inner();
    let (acts, before) = (bench.acts().await, digests(&bench));
    assert!(!tapes.is_empty() && !before.is_empty(), "the project holds tapes and tracks");

    session.project().save(&cx).await.expect("saved");
    assert!(folder.is_file(), "one project file under its name");
    session.project().close(&cx).await.expect("closed");
    session.open(&cx, at(&folder)).await.expect("opened again");
    assert_eq!(session.tapes().list(&cx).await.expect("the tapes").into_inner(), tapes, "the same tapes");
    assert_eq!(bench.acts().await, acts, "the same acts");
    assert_eq!(digests(&bench), before, "every track holds the same data");
    let peak = crate::big::peak_bytes();
    assert!(peak < PEAK_BYTES_MAX, "a peak of {peak} bytes");
}
