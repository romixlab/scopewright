//! Many files taken in at once (DATA-15): one that fails, a stop halfway, a folder, and one step of undo for all.

use crate::host::{ANNE, Session};
use crate::{came, imports, nothing_listed, read_as, rows, state, trial, why};
use eventfull_table_trial::counts_file;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use sw_data::import::{ImportError, Importer, Looked, SinkError};
use sw_imports::{
    FILES_MAX, FileBytes as _, From, Given, ImportHost as _, Imports, LeftOut, Many, NotBegun, Part, Several, SourceFile, TakeIn, Went,
};
use sw_session_api::JobStateOwned;
use ww_si::units::Item;
use ww_si::{Count, Index};

type At = Index<Item, u32>;
type Taken = Went<Result<Vec<String>, String>>;

/// A file of one table with `count` rows.
fn one(count: u16) -> Vec<u8> {
    let counts: Vec<u16> = (0..count).collect();
    counts_file(&[("curve", &counts)], &[])
}

/// Files of these names and bytes in the scratch folder.
fn files(session: &Session, files: &[(&str, &[u8])]) -> Vec<From> {
    let write = |(name, bytes): &(&str, &[u8])| {
        let at = session.root().join(name);
        fs::write(&at, bytes).expect("written");
        From::Disk(at)
    };
    files.iter().map(write).collect()
}

fn three(session: &Session) -> Vec<From> {
    files(session, &[("a.cnt", &one(3)), ("b.cnt", &one(4)), ("c.cnt", &one(5))])
}

fn picked(imports: &Imports, given: Vec<From>) -> Many {
    came(imports.pick_many(given)).unwrap_or_else(|error| panic!("a list: {error}"))
}

fn names(many: &Many) -> Vec<&str> {
    many.files().iter().map(|file| file.name.as_str()).collect()
}

/// All that `several`, which ran already, came to.
fn ended<T>(mut several: Several<T>) -> Went<T> {
    let went = several.poll();
    assert!(went.ended.is_some(), "it is over");
    let after = several.poll();
    assert!(after.files.is_empty() && after.ended.is_none(), "an answer is given once");
    went
}

fn looked(many: &Many, files: &[u32]) -> Vec<(At, Result<Looked, ImportError>)> {
    let went = ended(many.look(files.iter().map(|at| (Index::new(*at), read_as())).collect()));
    assert!(matches!(went.ended, Some(Ok(()))), "{:?}", went.ended);
    went.files
}

/// The first table of a file that was `looked` at, to `path`.
fn to(looked: &Looked, path: &str) -> TakeIn {
    TakeIn {
        seen: looked.seen(read_as()),
        parts: vec![Part {
            part: Index::new(0),
            path: path.to_owned(),
            conditions: Vec::new(),
        }],
        note: String::new(),
        is_replacing: false,
    }
}

/// The files of `many` to these paths, in order.
fn each(many: &Many, paths: &[&str]) -> Vec<(At, TakeIn)> {
    let places: Vec<u32> = (0..).take(paths.len()).collect();
    let looked = looked(many, &places);
    looked
        .into_iter()
        .zip(paths)
        .map(|((at, looked), path)| (at, to(&looked.expect("a good file"), path)))
        .collect()
}

/// What the file at `at` came to; `None` for one that was not reached.
fn of(taken: &Taken, at: u32) -> Option<&Result<Vec<String>, String>> {
    taken.files.iter().find(|(file, _)| *file == Index::new(at)).map(|(_, came)| came)
}

#[test]
fn many_files_are_one_job_and_one_step_of_undo() {
    let session = Session::new();
    let many = picked(&imports(&session), three(&session));
    assert_eq!(names(&many), ["a.cnt", "b.cnt", "c.cnt"]);
    assert_eq!(*many.left_out(), LeftOut::default());
    let several = many.take_in(each(&many, &["data/a", "data/b", "data/c"])).expect("begun");
    assert_eq!(several.steps(), Count::new(1));
    let taken = ended(several);
    assert_eq!(of(&taken, 1), Some(&Ok(vec!["data/b".to_owned()])));
    assert_eq!(session.listed(), ["data/a", "data/b", "data/c"]);
    assert_eq!((rows(&session, "data/a"), rows(&session, "data/c")), (Some(3), Some(5)));
    assert_eq!(state(&session), JobStateOwned::Done);
    session.store().undo().expect("one step");
    assert_eq!(["data/a", "data/b", "data/c"].map(|path| rows(&session, path)), [None; 3]);
}

#[test]
fn a_file_that_fails_does_not_stop_the_others() {
    let session = Session::new();
    let mut short = one(4);
    short.truncate(short.len() - 1);
    let mut given = files(&session, &[("a.cnt", &one(3)), ("b.cnt", &short), ("c.cnt", &one(5))]);
    given.push(From::Disk(session.root().join("gone.cnt")));
    let many = picked(&imports(&session), given);
    assert_eq!(names(&many), ["a.cnt", "b.cnt", "c.cnt", "gone.cnt"]);
    assert!(many.files()[3].offered.is_err(), "it is in the list, with the reason");
    let looked = looked(&many, &[0, 1, 2]);
    assert!(matches!(looked[1].1, Err(ImportError::Module(_))), "{:?}", looked[1].1);
    let good = |at: usize, path| (looked[at].0, to(looked[at].1.as_ref().expect("a good file"), path));
    let new = vec![good(0, "data/a"), good(2, "data/c")];
    // one of them changes after it was looked at
    fs::write(session.root().join("a.cnt"), one(9)).expect("written");
    let taken = ended(many.take_in(new).expect("begun"));
    let changed = of(&taken, 0).expect("it was reached").as_ref().expect_err("it changed");
    assert!(changed.contains("changed since it was looked at"), "{changed}");
    assert_eq!(of(&taken, 2), Some(&Ok(vec!["data/c".to_owned()])));
    assert_eq!(session.listed(), ["data/c"]);
    assert_eq!(state(&session), JobStateOwned::Done);
}

#[test]
fn an_import_of_which_every_file_fails_says_why() {
    let session = Session::new();
    let many = picked(&imports(&session), three(&session));
    let new = each(&many, &["data/a"]);
    fs::write(session.root().join("a.cnt"), one(8)).expect("written");
    let taken = ended(many.take_in(new).expect("begun"));
    assert!(matches!(taken.ended, Some(Err(ImportError::Changed(_)))), "{taken:?}");
    assert!(why(&state(&session)).contains("changed"));
    nothing_listed(&session);
}

#[test]
fn two_files_never_share_a_path() {
    let session = Session::new();
    let many = picked(&imports(&session), three(&session));
    let taken = ended(many.take_in(each(&many, &["data/a", "data/a", "data/c"])).expect("begun"));
    let second = of(&taken, 1).expect("it was reached").as_ref().expect_err("its path is in use");
    assert!(second.contains("another file of this import has the path data/a"), "{second}");
    assert_eq!(session.listed(), ["data/a", "data/c"]);
    assert_eq!(rows(&session, "data/a"), Some(3), "the first of them");
}

/// Imports whose job is stopped as the `left`-th file from the time it is set is read.
fn stopping(session: &Arc<Session>) -> (Imports, Arc<AtomicU32>) {
    let left = Arc::new(AtomicU32::new(u32::MAX));
    let (counts, stops) = (Arc::clone(&left), Arc::clone(session));
    let in_use = move || {
        // the readers in use are asked once for each file
        if counts.fetch_sub(1, Ordering::Relaxed) == 1 {
            let mut jobs = stops.work().jobs();
            let job = jobs.list().next().expect("a job").id;
            assert!(jobs.cancel(job));
        }
        vec![trial()]
    };
    (Imports::new(session.clone(), ANNE, Importer::in_place(), in_use), left)
}

#[test]
fn a_stop_halfway_keeps_the_files_that_were_read() {
    let session = Session::new();
    let (imports, left) = stopping(&session);
    let many = picked(&imports, three(&session));
    let new = each(&many, &["data/a", "data/b", "data/c"]);
    left.store(2, Ordering::Relaxed);
    let taken = ended(many.take_in(new).expect("begun"));
    assert_eq!(of(&taken, 0), Some(&Ok(vec!["data/a".to_owned()])));
    assert_eq!((of(&taken, 1), of(&taken, 2)), (None, None), "they were not reached");
    assert_eq!(session.listed(), ["data/a"]);
    assert_eq!(["data/a", "data/b", "data/c"].map(|path| rows(&session, path)), [Some(3), None, None]);
}

#[test]
fn a_stop_before_the_first_file_was_read_takes_nothing_in() {
    let session = Session::new();
    let (imports, left) = stopping(&session);
    let many = picked(&imports, three(&session));
    let new = each(&many, &["data/a", "data/b"]);
    left.store(1, Ordering::Relaxed);
    let taken = ended(many.take_in(new).expect("begun"));
    assert!(taken.files.is_empty() && matches!(taken.ended, Some(Err(ImportError::Cancelled))), "{taken:?}");
    assert_eq!(state(&session), JobStateOwned::Cancelled);
    nothing_listed(&session);
}

#[test]
fn many_files_go_to_no_other_project_and_to_none_for_one_who_left() {
    for is_other in [false, true] {
        let session = Session::new();
        let many = picked(&imports(&session), three(&session));
        let new = each(&many, &["data/a", "data/b"]);
        session.hold_work();
        let mut several = many.take_in(new.clone()).expect("begun");
        if is_other {
            session.open_another();
        } else {
            session.stop_actors();
        }
        session.run_held();
        assert!(matches!(several.poll().ended, Some(Err(ImportError::Cancelled))), "other project: {is_other}");
        nothing_listed(&session);
        let again = many.take_in(new).map(|_several| ());
        assert!(matches!(again, Err(NotBegun::OtherProject | NotBegun::Stopped)), "{again:?}");
    }
}

/// A folder with files that a reader knows, one that none knows, and a folder below.
fn folder(session: &Session) -> PathBuf {
    let folder = session.root().join("spectra");
    fs::create_dir_all(folder.join("below")).expect("made");
    let write = |path: &Path, bytes: &[u8]| fs::write(path, bytes).expect("written");
    write(&folder.join("b.cnt"), &one(4));
    write(&folder.join("a.cnt"), &one(3));
    write(&folder.join("notes.md"), b"nothing to measure here");
    write(&folder.join("below").join("c.cnt"), &one(5));
    folder
}

#[test]
fn a_folder_gives_the_files_right_in_it_that_a_reader_knows() {
    let session = Session::new();
    let many = picked(&imports(&session), vec![From::Disk(folder(&session))]);
    assert_eq!(names(&many), ["a.cnt", "b.cnt"]);
    let left = LeftOut {
        unknown: vec!["notes.md".to_owned()],
        others: vec!["below".to_owned()],
        ..LeftOut::default()
    };
    assert_eq!(*many.left_out(), left);
}

#[test]
fn one_thing_given_is_a_file_or_a_folder() {
    let session = Session::new();
    let (imports, folder) = (imports(&session), folder(&session));
    let given = |path: PathBuf| came(imports.pick_any(From::Disk(path))).unwrap_or_else(|error| panic!("open: {error}"));
    assert!(matches!(given(folder.join("a.cnt")), Given::File(file) if file.file().name() == "a.cnt"));
    assert!(matches!(given(folder), Given::Folder(many) if names(&many) == ["a.cnt", "b.cnt"]));
}

#[test]
fn files_past_the_limit_are_named() {
    let session = Session::new();
    let held = |n: u32| From::Held(SourceFile::held(&format!("{n}.cnt"), one(1).into()));
    let many = picked(&imports(&session), (0..FILES_MAX.get() + 2).map(held).collect());
    assert_eq!(many.files().len(), 1000);
    assert_eq!(many.left_out().over, ["1000.cnt", "1001.cnt"]);
}

#[test]
fn a_path_taken_meanwhile_keeps_only_its_file_out() {
    let session = Session::new();
    let imports = imports(&session);
    let many = picked(&imports, three(&session));
    let new = each(&many, &["data/a", "data/b"]);
    ended(many.take_in(vec![new[0].clone()]).expect("begun"));
    let taken = ended(many.take_in(new).expect("begun"));
    assert!(of(&taken, 0).is_some_and(Result::is_err), "{taken:?}");
    assert_eq!(session.listed(), ["data/a", "data/b"]);
    let one_of_them = came(imports.pick(From::Disk(session.root().join("c.cnt")))).unwrap_or_else(|error| panic!("a file: {error}"));
    let look = came(one_of_them.look(read_as())).expect("a good file");
    let again = came(one_of_them.take_in(to(&look, "data/b")).expect("begun"));
    assert!(matches!(again, Err(ImportError::Sink(SinkError::Refused(_)))), "one file as before: {again:?}");
}
