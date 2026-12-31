//! Which programs on PATH are listed (DATA-24), by folders and a PATH made for each test. None of them is started.

use super::{FOLDERS_MAX, HiddenProgram, Listing, OnPath, PROGRAMS_MAX, Room, programs};
use crate::Work;
use crate::agreed::{Agreed, agree};
use crate::judge::{One, Own, Place, ProgramRow, rows};
use crate::tests::made::{allowed, bin, file, make_program, shape};
use eventfull_module_host::{AllowList, Standing, path_text, read_module};
use shrink_wrap::SerializeShrinkWrapOwned as _;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use sw_modules::InUse;
use ww_si::Bytes;

const MODULE: &str = "org.example.made";

/// A program `name` in `folder`, without a shape file.
fn bare(folder: &Path, name: &str) -> PathBuf {
    let program = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&program, "a program").expect("written");
    make_program(&program);
    // as the system resolves it, which is how it is listed
    let folder = if cfg!(windows) {
        folder.to_owned()
    } else {
        folder.canonicalize().expect("it is there")
    };
    folder.join(program.file_name().expect("it has a name"))
}

/// A program `name` in `folder` whose shape file says that it is the module `id`, with a step.
fn module(folder: &Path, name: &str, id: &str) -> PathBuf {
    let program = bare(folder, name);
    let says = shape(id, &[Work::Step]).to_ww_bytes_owned().expect("it has a wire form");
    std::fs::write(super::beside(&program, ".shape"), says).expect("written");
    program
}

fn path(folders: &[&Path]) -> OsString {
    std::env::join_paths(folders).expect("no name has a separator")
}

/// What a look at `path` adds to `found`, and what it leaves out.
fn look(path: &OsString, mut found: Vec<One>) -> (Vec<One>, OnPath) {
    let left_out = Listing::of(path).read(&mut found);
    (found, left_out)
}

fn paths(found: &[One]) -> Vec<&str> {
    found.iter().map(|one| one.path.as_str()).collect()
}

/// The rows of `found` beside what `list` allows.
fn judged(found: &[One], list: &AllowList) -> Vec<ProgramRow> {
    rows(found, &Agreed::of(list.clone()), &Own::of(&InUse::own()), &[])
}

#[test]
fn a_program_on_path_is_listed_with_its_folder_and_new() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let folder = bin(root.path(), "bin");
    let program = module(&folder, "scopewright-tones", MODULE);
    let (found, left_out) = look(&path(&[&folder]), Vec::new());
    assert_eq!(left_out, OnPath::default());
    let rows = judged(&found, &AllowList::default());
    let [row] = rows.as_slice() else { panic!("one program: {rows:?}") };
    assert_eq!((row.path.as_str(), row.place), (path_text(&program).as_str(), Place::Path));
    assert_eq!(row.folder(), path_text(program.parent().expect("a folder")));
    assert_eq!(row.module.as_ref().expect("its files read").1, Standing::New);
}

#[test]
fn a_program_on_path_is_allowed_by_the_hash_of_its_files() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let folder = bin(root.path(), "bin");
    let program = module(&folder, "scopewright-tones", MODULE);
    let mut list = AllowList::default();
    let files = read_module(&program).expect("its files read");
    allowed(&mut list, &files);
    agree(&mut list, &files, &[Work::Step]).expect("the list takes it");
    let standing = || {
        let (found, _) = look(&path(&[&folder]), Vec::new());
        judged(&found, &list).remove(0).module.expect("its files read").1
    };
    assert!(matches!(standing(), Standing::Allowed(_)), "these very files were allowed");
    std::fs::write(&program, "another program").expect("written");
    assert!(matches!(standing(), Standing::Changed { .. }), "other files ask again");
}

/// The program would leave a file behind if anything ran it.
#[cfg(unix)]
#[test]
fn a_program_without_a_shape_file_is_listed_with_the_reason_and_never_started() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let folder = bin(root.path(), "bin");
    let ran = root.path().join("ran");
    let program = bare(&folder, "scopewright-tones");
    std::fs::write(&program, format!("#!/bin/sh\ntouch '{}'\n", ran.display())).expect("written");
    let (found, _) = look(&path(&[&folder]), Vec::new());
    let rows = judged(&found, &AllowList::default());
    let [row] = rows.as_slice() else { panic!("one program: {rows:?}") };
    let why = row.module.as_ref().expect_err("nothing says what it does");
    assert!(why.contains("has to be allowed before it can say what it does"), "{why}");
    assert!(!ran.exists(), "it was started");
}

#[test]
fn only_programs_named_as_modules_are_listed_and_none_of_scopewrights_own() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let folder = bin(root.path(), "bin");
    for name in [
        "scopewright",
        "scopewright-launch",
        "sw_worker",
        "scopewright-",
        "scopewrighttones",
        "tones",
    ] {
        bare(&folder, name);
    }
    // a file that is no program, and a folder
    std::fs::write(folder.join("scopewright-notes.txt"), "no program").expect("written");
    std::fs::create_dir(folder.join("scopewright-folder")).expect("a scratch folder");
    let program = module(&folder, "scopewright-tones", MODULE);
    let (found, _) = look(&path(&[&folder]), Vec::new());
    assert_eq!(paths(&found), [path_text(&program)]);
}

#[test]
fn an_empty_and_a_relative_entry_do_not_count_and_a_missing_folder_is_no_matter() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let folder = bin(root.path(), "bin");
    let program = module(&folder, "scopewright-tones", MODULE);
    let none = root.path().join("none");
    let entries: [&Path; 5] = [Path::new(""), Path::new("bin"), &none, &folder, &folder];
    let (found, left_out) = look(&path(&entries), Vec::new());
    assert_eq!(paths(&found), [path_text(&program)], "a folder named twice counts once");
    assert!(left_out.hidden.is_empty(), "{left_out:?}");
    let [empty, relative] = left_out.skipped.as_slice() else {
        panic!("two entries: {left_out:?}")
    };
    assert!(empty.folder.is_empty() && empty.why.contains("empty entry"), "{empty:?}");
    assert!(relative.folder == "bin" && relative.why.contains("not a whole path"), "{relative:?}");
}

#[cfg(unix)]
#[test]
fn a_folder_that_others_can_write_to_does_not_count() {
    let root = tempfile::tempdir().expect("a scratch folder");
    // whether a group's right to write counts depends on who is in it; sw_paths has the tests of that
    for mode in [0o757, 0o777, 0o1777] {
        let folder = bin(root.path(), &format!("bin-{mode:o}"));
        module(&folder, "scopewright-tones", MODULE);
        crate::tests::made::set_mode(&folder, mode);
        let (found, left_out) = look(&path(&[&folder]), Vec::new());
        assert!(found.is_empty(), "{mode:o}: {:?}", paths(&found));
        let [skipped] = left_out.skipped.as_slice() else {
            panic!("one folder: {left_out:?}")
        };
        assert!(skipped.why.contains("others than you can write to it"), "{skipped:?}");
    }
}

#[test]
fn the_first_of_two_programs_with_one_name_hides_the_other() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (one, two) = (bin(root.path(), "one"), bin(root.path(), "two"));
    let first = module(&one, "scopewright-tones", MODULE);
    let second = module(&two, "scopewright-tones", "org.example.other");
    for (path, wins, hidden) in [(path(&[&one, &two]), &first, &second), (path(&[&two, &one]), &second, &first)] {
        let (found, left_out) = look(&path, Vec::new());
        assert_eq!(paths(&found), [path_text(wins)]);
        let hidden = HiddenProgram { path: path_text(hidden), by: path_text(wins) };
        assert_eq!(left_out.hidden, [hidden]);
    }
}

#[test]
fn a_program_of_the_module_folders_goes_before_one_on_path_by_name_and_by_id() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let folder = bin(root.path(), "bin");
    let by_id = module(&folder, "scopewright-tones", MODULE);
    let by_name = module(&folder, "scopewright-same", "org.example.other");
    let of_folder = |program: &Path| One::new(program, Place::Person, read_module(program).map_err(|error| error.to_string()));
    let same_id = file(root.path(), "a program", &shape(MODULE, &[Work::Step])).program;
    let same_name = module(&bin(root.path(), "modules"), "scopewright-same", "org.example.third");
    let (found, left_out) = look(&path(&[&folder]), vec![of_folder(&same_id), of_folder(&same_name)]);
    assert_eq!(paths(&found), [path_text(&same_id), path_text(&same_name)]);
    let hidden = |path: &Path, by: &Path| HiddenProgram { path: path_text(path), by: path_text(by) };
    assert_eq!(left_out.hidden, [hidden(&by_name, &same_name), hidden(&by_id, &same_id)]);
}

/// Puts a link called `name` into `folder` that leads `to` a program, in the place of one there.
#[cfg(unix)]
fn link(folder: &Path, name: &str, to: &Path) {
    let link = folder.join(name);
    if link.is_symlink() {
        std::fs::remove_file(&link).expect("the test's own link");
    }
    std::os::unix::fs::symlink(to, link).expect("a link");
}

/// As a package manager installs it. Its answer holds for the bytes, so another target asks again.
#[cfg(unix)]
#[test]
fn a_link_is_the_program_it_leads_to_under_its_own_name() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (folder, kept) = (bin(root.path(), "bin"), bin(root.path(), "kept"));
    let (one, two) = (module(&kept, "tones-1", MODULE), module(&kept, "tones-2", MODULE));
    std::fs::write(&two, "another program").expect("written");
    let mut list = AllowList::default();
    let files = read_module(&one).expect("its files read");
    allowed(&mut list, &files);
    agree(&mut list, &files, &[Work::Step]).expect("the list takes it");
    let row = || {
        let (found, left_out) = look(&path(&[&folder]), Vec::new());
        assert_eq!(left_out, OnPath::default());
        judged(&found, &list).remove(0)
    };

    link(&folder, "scopewright-tones", &one);
    let first = row();
    assert_eq!((first.program.as_str(), first.real), ("scopewright-tones", Some(path_text(&one))));
    let (file, standing) = first.module.expect("its files read");
    assert_eq!(file.program, one, "it is started where it really lies");
    assert!(matches!(standing, Standing::Allowed(_)), "{standing:?}");

    link(&folder, "scopewright-tones", &two);
    let next = row();
    assert_eq!(next.real, Some(path_text(&two)));
    let (_, standing) = next.module.expect("its files read");
    assert!(matches!(standing, Standing::Changed { .. }), "{standing:?}");
}

#[cfg(unix)]
#[test]
fn a_link_into_a_folder_that_others_can_write_to_is_not_read() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (folder, open) = (bin(root.path(), "bin"), bin(root.path(), "open"));
    link(&folder, "scopewright-tones", &module(&open, "tones", MODULE));
    crate::tests::made::set_mode(&open, 0o777);
    let (found, _) = look(&path(&[&folder]), Vec::new());
    let [one] = found.as_slice() else {
        panic!("one program: {:?}", paths(&found))
    };
    let why = one.file.as_ref().expect_err("others can change it");
    assert!(why.contains("It is a link into") && why.contains("others than you can write to it"), "{why}");
}

#[cfg(unix)]
#[test]
fn a_link_to_the_app_is_no_module_and_two_to_one_program_are_one() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (folder, kept) = (bin(root.path(), "bin"), bin(root.path(), "kept"));
    link(&folder, "scopewright-nightly", &bare(&kept, "scopewright"));
    let program = module(&kept, "tones", MODULE);
    link(&folder, "scopewright-a", &program);
    link(&folder, "scopewright-b", &program);
    let (found, left_out) = look(&path(&[&folder]), Vec::new());
    let [one] = found.as_slice() else {
        panic!("one program: {:?}", paths(&found))
    };
    assert_eq!(one.program, "scopewright-a");
    let [hidden] = left_out.hidden.as_slice() else {
        panic!("one program: {left_out:?}")
    };
    assert!(hidden.path.ends_with("scopewright-b") && hidden.by == one.path, "{hidden:?}");
}

#[test]
fn past_the_limits_the_rest_is_named_as_not_read() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let folder = bin(root.path(), "bin");
    for at in 0..=PROGRAMS_MAX {
        bare(&folder, &format!("scopewright-{at:03}"));
    }
    let (found, left_out) = look(&path(&[&folder]), Vec::new());
    assert_eq!(found.len(), PROGRAMS_MAX);
    let [skipped] = left_out.skipped.as_slice() else {
        panic!("one folder: {left_out:?}")
    };
    assert!(skipped.why.contains("the rest is not listed"), "{skipped:?}");

    let many: Vec<PathBuf> = (0..=FOLDERS_MAX).map(|at| root.path().join(format!("none-{at}"))).collect();
    let many: Vec<&Path> = many.iter().map(PathBuf::as_path).chain([folder.as_path()]).collect();
    let (found, left_out) = look(&path(&many), Vec::new());
    assert!(found.is_empty(), "its folder comes after the last one read");
    assert_eq!(left_out.skipped.len(), 1, "{left_out:?}");

    assert!(programs(&folder, PROGRAMS_MAX + 1).is_ok(), "as many files as it may have");
    let why = programs(&folder, PROGRAMS_MAX).expect_err("one more");
    assert!(why.contains("more than 64 files"), "{why}");
}

#[test]
fn programs_that_are_too_large_together_are_not_read() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let folder = bin(root.path(), "bin");
    module(&folder, "scopewright-one", MODULE);
    module(&folder, "scopewright-two", "org.example.other");
    let mut found = Vec::new();
    let room = Room(Bytes::new(u64::try_from("a program".len()).expect("a few bytes")));
    Listing::of(&path(&[&folder])).read_within(&mut found, room);
    let [one, two] = found.as_slice() else {
        panic!("two programs: {:?}", paths(&found))
    };
    assert!(one.file.is_ok(), "{:?}", one.file);
    assert!(two.file.as_ref().is_err_and(|why| why.contains("too large together")), "{:?}", two.file);
}
