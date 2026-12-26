//! Folders and projects attached.

use crate::made::{Bench, GAIN, has_gains, in_place, len, project, put_file, put_table};
use sw_api_types::DataPlaceOwned;
use sw_data_api::{DataError, DiskError, PathError};
use sw_places::{ATTACHED_MAX, Places};

fn attached(name: &str) -> DataPlaceOwned {
    DataPlaceOwned::Attached(len(name))
}

fn refused(why: PathError) -> DataError {
    DataError::Path { why }
}

#[test]
fn a_folder_is_listed_and_read_and_let_go() {
    let bench = Bench::new();
    let folder = bench.root.path().join("measured");
    std::fs::create_dir_all(folder.join("may")).expect("made");
    std::fs::write(folder.join("may/one.csv"), "a,b\n1,2\n").expect("written");
    bench.places.attach("drive", &folder).expect("attached");
    assert_eq!(bench.paths(attached("drive")), ["files/may/one.csv"]);
    // another run of the app has it too
    let again = Places::new(bench.library(""));
    let places = again.list().expect("listed");
    assert_eq!(
        places.iter().map(|one| one.place.clone()).collect::<Vec<_>>(),
        [DataPlaceOwned::Project, DataPlaceOwned::Pc, attached("drive")]
    );
    bench.take(&[in_place("drive", "files/may/one.csv")], false).expect("taken");
    assert!(sw_data::files::find(&bench.store, "files/may/one.csv").is_ok());

    bench.places.detach("drive").expect("let go");
    assert_eq!(bench.places.detach("drive"), Err(refused(PathError::NoPlace)));
    assert!(folder.join("may/one.csv").exists());
}

#[test]
fn the_data_of_another_project_is_read_while_it_is_written() {
    let bench = Bench::new();
    let file = bench.root.path().join("other.wwt");
    let other = project(&file);
    put_table(&other, GAIN, &[4.0]);
    bench.places.attach("other", &file).expect("attached");
    assert_eq!(bench.paths(attached("other")), [GAIN]);
    put_file(&other, "files/notes.md", b"notes");
    other.close().expect("saved");
    assert_eq!(bench.paths(attached("other")), [GAIN, "files/notes.md"]);
    bench.take(&[in_place("other", GAIN), in_place("other", "files/notes.md")], false).expect("taken");
    assert!(has_gains(&bench.store, GAIN, &[4.0]));
}

#[test]
fn a_place_that_is_not_here_stays_listed() {
    let bench = Bench::new();
    let folder = bench.root.path().join("stick");
    std::fs::create_dir(&folder).expect("made");
    bench.places.attach("stick", &folder).expect("attached");
    std::fs::remove_dir(&folder).expect("unplugged");
    let places = bench.places.list().expect("listed");
    let stick = places.iter().find(|one| one.place == attached("stick")).expect("listed");
    assert!(!stick.is_here);
    let gone = bench.places.find(&in_place("stick", "files/a"));
    assert_eq!(gone.expect_err("not here"), refused(PathError::NoPlace));
}

#[test]
fn a_name_is_given_once_and_names_a_folder_or_a_project() {
    let bench = Bench::new();
    let (root, places) = (&bench.root.path().join("data"), &bench.places);
    std::fs::create_dir(root).expect("made");
    places.attach("a", root).expect("attached");
    assert_eq!(places.attach("a", root), Err(refused(PathError::Taken)));
    for name in ["", "..", "a/b", "two\nlines", &"n".repeat(65)] {
        assert_eq!(places.attach(name, root), Err(refused(PathError::Malformed)), "{name:?}");
    }
    let text = root.join("a.txt");
    std::fs::write(&text, "a").expect("written");
    for path in [text, root.join("none")] {
        assert_eq!(places.attach("b", &path), Err(DataError::Disk { why: DiskError::NotFound }));
    }
    for at in 1..ATTACHED_MAX {
        places.attach(&format!("n{at}"), root).expect("attached");
    }
    assert_eq!(places.attach("more", root), Err(refused(PathError::TooMany)));
}

#[test]
fn a_damaged_list_is_told_and_not_written_over() {
    let bench = Bench::new();
    std::fs::create_dir_all(bench.library("")).expect("made");
    std::fs::write(bench.library("attached.json"), "no list").expect("written");
    let folder = bench.root.path().join("data");
    std::fs::create_dir(&folder).expect("made");
    assert_eq!(bench.places.attach("a", &folder), Err(DataError::Damaged));
    assert_eq!(std::fs::read_to_string(bench.library("attached.json")).expect("read"), "no list");
}

#[test]
fn a_folder_with_what_the_app_keeps_is_not_attached() {
    let bench = Bench::new();
    for folder in [bench.root.path().to_owned(), bench.library("")] {
        assert_eq!(bench.places.attach("all", &folder), Err(DataError::Disk { why: DiskError::Refused }));
    }
    assert_eq!(bench.places.list().expect("listed").len(), 2);
}
