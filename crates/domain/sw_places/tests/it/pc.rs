//! What this PC keeps: listed, found and read.

use crate::made::{Bench, GAIN, has_gains, in_place, on_pc, put_file, put_table};
use sw_api_types::DataPlaceOwned;
use sw_data::files::Reads;
use sw_data_api::{
    DataError, DiskError, EntryKindOwned, EntryQueryOwned, EntrySort, EntryStateOwned, KindFilter, PartContentOwned, PartWanted, PathError,
};
use sw_places::Found;
use ww_si::{Count, Index};

/// Puts `text` into the library as the file `path`, as a person would by hand.
pub(crate) fn write(bench: &Bench, path: &str, text: &str) {
    let file = bench.library(path);
    std::fs::create_dir_all(file.parent().expect("a folder")).expect("made");
    std::fs::write(file, text).expect("written");
}

fn refused(why: PathError) -> DataError {
    DataError::Path { why }
}

#[test]
fn a_pc_that_keeps_nothing_lists_nothing() {
    assert!(Bench::new().list(DataPlaceOwned::Pc).is_empty());
}

#[test]
fn every_kind_that_is_kept_is_listed_by_its_path() {
    let bench = Bench::new();
    put_table(&bench.store, GAIN, &[1.0, 2.0, 3.0]);
    put_file(&bench.store, "files/setup/notes.md", b"# Setup");
    bench.keep(&[GAIN, "files/setup/notes.md"], false).expect("kept");
    write(&bench, "scripts/blink.rhai", "print(1);");
    write(&bench, "i2c/pw0.i2c.json", "{}");
    write(&bench, "files/.hidden", "not listed");

    let all = bench.list(DataPlaceOwned::Pc);
    let paths: Vec<_> = all.iter().map(|entry| entry.path.0.as_str()).collect();
    assert_eq!(paths, [GAIN, "files/i2c/pw0.i2c.json", "files/setup/notes.md", "scripts/blink"]);
    assert_eq!(all[0].kind, EntryKindOwned::Table { rows: Count::new(3), columns: Count::new(1) });
    assert!(matches!(&all[2].kind, EntryKindOwned::File { media_type } if media_type.as_str() == "text/markdown"));
    assert!(all.iter().all(|entry| entry.state == EntryStateOwned::Whole && entry.by_name.is_none()));

    let scripts = EntryQueryOwned {
        place: DataPlaceOwned::Pc,
        under: None,
        kind: Some(KindFilter::Scripts),
        text: None,
        sort: EntrySort::Path,
    };
    let scripts = bench.places.page(&scripts, None).expect("listed");
    assert_eq!(scripts.entries.len(), 1);
}

#[test]
fn a_table_is_described_and_read_by_the_path_it_is_kept_at() {
    let bench = Bench::new();
    put_table(&bench.store, GAIN, &[1.0, 5.0]);
    bench.keep(&[GAIN], false).expect("kept");
    let detail = bench.places.describe(&on_pc(GAIN), None).expect("described");
    assert_eq!(detail.info.path.0.as_str(), GAIN);
    assert_eq!((detail.columns[0].least, detail.columns[0].most), (Some(1.0), Some(5.0)));
    assert_eq!(detail.note.as_str(), "from the bench");
    let Found::Stored { project, path } = bench.places.find(&on_pc(GAIN)).expect("there") else {
        panic!("a table lies in a project file");
    };
    assert!(has_gains(&project.store, path.0.as_str(), &[1.0, 5.0]));

    // renamed by hand, it is the same table under its new name
    std::fs::rename(bench.library("data/sweeps/gain.wwt"), bench.library("data/other.wwt")).expect("renamed");
    assert_eq!(bench.paths(DataPlaceOwned::Pc), ["data/other"]);
    assert!(bench.places.describe(&on_pc("data/other"), None).is_ok());
}

#[test]
fn a_file_is_read_in_lines_and_as_it_is_now() {
    let bench = Bench::new();
    write(&bench, "files/log.txt", "one\ntwo\n");
    let reads = Reads::default();
    let lines = || {
        let found = bench.places.find(&on_pc("files/log.txt")).expect("there");
        let wanted = PartWanted::LinesFrom { line: Index::new(1), lines: Count::new(5) };
        let part = reads.part_of(found.source().expect("a file"), &on_pc("files/log.txt"), wanted).expect("read");
        match part.content {
            PartContentOwned::Text(text) => text.into_inner(),
            other => panic!("a text: {other:?}"),
        }
    };
    assert_eq!(lines(), "two\n");
    write(&bench, "files/log.txt", "one\ntwo\nthree\n");
    assert_eq!(lines(), "two\nthree\n");
}

#[test]
fn a_project_file_that_does_not_read_is_listed_as_damaged() {
    let bench = Bench::new();
    write(&bench, "data/broken.wwt", "no project");
    let all = bench.list(DataPlaceOwned::Pc);
    assert_eq!(all.len(), 1);
    assert!(matches!(all[0].state, EntryStateOwned::Damaged { .. }));
}

#[test]
fn no_path_leads_out_of_the_library() {
    let bench = Bench::new();
    write(&bench, "files/a.txt", "a");
    std::fs::write(bench.root.path().join("secret"), "secret").expect("written");
    for path in [
        "files/../../secret",
        "files/./a.txt",
        "files/.hidden",
        "scripts/../a",
        "settings/a.b",
    ] {
        assert_eq!(bench.places.find(&on_pc(path)).expect_err(path), refused(PathError::NothingThere), "{path}");
    }
    assert_eq!(
        bench.places.find(&in_place("nowhere", "files/a.txt")).expect_err("none"),
        refused(PathError::NoPlace)
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(bench.root.path().join("secret"), bench.library("files/link")).expect("linked");
        std::os::unix::fs::symlink(bench.root.path(), bench.library("files/out")).expect("linked");
        assert_eq!(bench.paths(DataPlaceOwned::Pc), ["files/a.txt"]);
        for path in ["files/link", "files/out/secret"] {
            assert_eq!(bench.places.find(&on_pc(path)).expect_err(path), refused(PathError::NothingThere), "{path}");
        }
        put_file(&bench.store, "files/out/new.txt", b"new");
        assert_eq!(
            bench.keep(&["files/out/new.txt"], false).expect_err("a link"),
            DataError::Disk { why: DiskError::Io }
        );
        assert!(!bench.root.path().join("new.txt").exists());
    }
}
