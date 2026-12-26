//! What this PC keeps, renamed and removed.

use crate::made::{Bench, GAIN, has_gains, on_pc, put_file, put_table};
use crate::pc::write;
use sw_api_types::DataPlaceOwned;
use sw_data_api::{DataError, DiskError, PathError};
use sw_places::Found;

const NOTES: &str = "files/setup/notes.md";

fn refused(why: PathError) -> Result<(), DataError> {
    Err(DataError::Path { why })
}

fn kept() -> Bench {
    let bench = Bench::new();
    put_table(&bench.store, GAIN, &[1.0, 5.0]);
    put_file(&bench.store, NOTES, b"# Setup");
    bench.keep(&[GAIN, NOTES], false).expect("kept");
    write(&bench, "scripts/blink.rhai", "print(1);");
    write(&bench, "i2c/pw0.i2c.json", "{}");
    bench
}

fn paths(bench: &Bench) -> Vec<String> {
    bench.paths(DataPlaceOwned::Pc)
}

#[test]
fn each_kind_is_found_under_its_new_name_alone() {
    let bench = kept();
    // read before: the project file that keeps it is open
    bench.places.find(&on_pc(GAIN)).expect("there");
    bench.places.rename(GAIN, "data/cold").expect("renamed");
    bench.places.rename(NOTES, "files/bench/first.md").expect("renamed");
    bench.places.rename("scripts/blink", "scripts/flash").expect("renamed");
    assert_eq!(paths(&bench), ["data/cold", "files/bench/first.md", "files/i2c/pw0.i2c.json", "scripts/flash"]);
    let Found::Stored { project, path } = bench.places.find(&on_pc("data/cold")).expect("there") else {
        panic!("a table lies in a project file");
    };
    assert!(has_gains(&project.store, path.0.as_str(), &[1.0, 5.0]));
    assert!(!bench.library("files/setup").exists(), "an empty folder would take the name of a file");
}

#[test]
fn a_rename_that_is_refused_changes_nothing() {
    let bench = kept();
    write(&bench, "files/other.md", "other");
    let before = paths(&bench);
    let rename = |from, to| bench.places.rename(from, to);
    assert_eq!(rename(NOTES, "files/other.md"), Err(DataError::Disk { why: DiskError::Exists }));
    assert_eq!(rename(NOTES, "data/notes"), refused(PathError::WrongRoot));
    assert_eq!(rename(NOTES, "files/i2c/pw1.i2c.json"), refused(PathError::ReadOnly), "it would be sent to devices");
    assert_eq!(rename("files/i2c/pw0.i2c.json", "files/list.json"), refused(PathError::ReadOnly));
    assert_eq!(rename("scripts/blink", "scripts/a/b"), refused(PathError::Malformed));
    assert_eq!(rename("files/none.md", "files/new/some.md"), refused(PathError::NothingThere));
    assert!(rename(NOTES, "files/../../notes.md").is_err());
    assert_eq!(paths(&bench), before);
    assert_eq!(std::fs::read_to_string(bench.library("files/other.md")).expect("there"), "other");
    assert!(!bench.library("files/new").exists());
}

#[test]
fn entries_are_removed_all_or_none_and_damaged_ones_too() {
    let bench = kept();
    write(&bench, "data/broken.wwt", "no project");
    let before = paths(&bench);
    assert_eq!(bench.places.remove(&[NOTES, "files/none.md"]), refused(PathError::NothingThere));
    assert_eq!(bench.places.remove(&[NOTES, "files/i2c/pw0.i2c.json"]), refused(PathError::ReadOnly));
    assert_eq!(bench.places.remove(&["files/setup"]), refused(PathError::NothingThere), "a folder is no entry");
    assert_eq!(paths(&bench), before);
    bench.places.remove(&[GAIN, NOTES, "data/broken", "scripts/blink"]).expect("removed");
    assert_eq!(paths(&bench), ["files/i2c/pw0.i2c.json"]);
}

/// A link in the library leads to what is not kept there.
#[cfg(unix)]
#[test]
fn what_a_link_leads_to_stays() {
    let bench = kept();
    let outside = bench.root.path().join("outside");
    std::fs::create_dir(&outside).expect("made");
    std::fs::write(outside.join("mine.txt"), "mine").expect("written");
    std::os::unix::fs::symlink(&outside, bench.library("files/link")).expect("linked");
    assert_eq!(bench.places.remove(&["files/link/mine.txt"]), refused(PathError::NothingThere));
    let into = bench.places.rename(NOTES, "files/link/notes.md");
    assert_eq!(into, Err(DataError::Disk { why: DiskError::Refused }));
    assert!(outside.join("mine.txt").exists());
    assert!(bench.library("files/setup/notes.md").exists());
}
