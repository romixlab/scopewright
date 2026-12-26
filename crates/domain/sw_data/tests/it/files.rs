//! Files put in, read, changed, removed and taken out.

use core::ops::ControlFlow;
use eventfull_core::{Actor, ActorId as StoreActor};
use eventfull_store::{Store, StoreOptions};
use std::path::Path;
use std::sync::Arc;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, LimitError};
use sw_data::disk::{NotOut, Taking, places, room, write_out};
use sw_data::edit;
use sw_data::files::{FileWriter, Giver, PUTS_MAX, PUTS_OF_ONE_MAX, Puts, Reads, Room, find, media_type};
use sw_data::fixtures::{GOOD_NAMES, HOSTILE_NAMES};
use sw_data::seen::Removing;
use sw_data_api::{
    DATA_REPLY_MAX, DataError, DiskError, EntryChangeOwned, FilePartOwned, NewPartOwned, PartContentOwned, PartWanted, PathError,
    TableError,
};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Index};

const PATH: &str = "files/notes.md";

fn by(n: u64) -> Actor {
    Actor { id: StoreActor(n), session: 0 }
}

fn store(root: &Path) -> Arc<Store> {
    Arc::new(Store::open(&root.join("p.wwt"), StoreOptions::deterministic()).expect("a project"))
}

fn path_error(why: PathError) -> DataError {
    DataError::Path { why }
}

fn put(store: &Arc<Store>, path: &str, bytes: &[u8]) {
    let mut file = FileWriter::begin(store, path, false).expect("a free path");
    file.write(bytes).expect("written");
    file.finish(by(1)).expect("listed");
}

fn data_path(path: &str) -> DataPathOwned {
    DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path"))
}

fn read(store: &Store, reads: &Reads, wanted: PartWanted) -> Result<FilePartOwned, DataError> {
    let at = DataRefOwned { place: DataPlaceOwned::Project, path: data_path(PATH) };
    reads.part(store, &at, wanted)
}

fn lines(line: u64, lines: u32) -> PartWanted {
    PartWanted::LinesFrom { line: Index::new(line), lines: Count::new(lines) }
}

fn text(part: &FilePartOwned) -> &str {
    match &part.content {
        PartContentOwned::Text(text) => text,
        other => panic!("a text: {other:?}"),
    }
}

fn bytes(part: &FilePartOwned) -> &[u8] {
    match &part.content {
        PartContentOwned::Bytes(bytes) => bytes,
        other => panic!("bytes: {other:?}"),
    }
}

/// The bytes a part takes as JSON at most: a number and its comma, or a text escaped.
fn json_len(part: &FilePartOwned) -> usize {
    match &part.content {
        PartContentOwned::Bytes(bytes) => bytes.iter().map(|byte| byte.to_string().len() + 1).sum(),
        PartContentOwned::Text(text) => format!("{:?}", text.as_str()).len(),
        PartContentOwned::Unknown(_) => 0,
    }
}

#[test]
fn a_file_is_listed_once_it_is_whole_and_one_undo_takes_it_back() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let mut file = FileWriter::begin(&store, PATH, false).expect("a free path");
    file.write(b"# Notes\n").expect("written");
    file.write(b"more\n").expect("written");
    assert_eq!(find(&store, PATH), Err(path_error(PathError::NothingThere)));
    file.finish(by(1)).expect("listed");
    assert_eq!(find(&store, PATH).expect("there").len, 13);
    let whole = read(&store, &Reads::default(), lines(0, 10)).expect("readable");
    assert_eq!((text(&whole), whole.media_type.as_str()), ("# Notes\nmore\n", "text/markdown"));
    assert_eq!((whole.left_out.get(), whole.next), (0, None));
    store.undo_as(by(1)).expect("taken back");
    assert_eq!(find(&store, PATH), Err(path_error(PathError::NothingThere)));
}

#[test]
fn a_path_in_use_keeps_its_file_also_when_it_was_taken_meanwhile() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let slow = FileWriter::begin(&store, PATH, false).expect("a free path");
    put(&store, PATH, b"first");
    let kept = find(&store, PATH).expect("there");
    assert_eq!(slow.finish(by(2)), Err(path_error(PathError::Taken)));
    assert!(matches!(FileWriter::begin(&store, PATH, false), Err(DataError::Path { why: PathError::Taken })));
    assert_eq!(find(&store, PATH), Ok(kept));
    let mut over = FileWriter::begin(&store, PATH, true).expect("it says replace");
    over.write(b"second").expect("written");
    over.finish(by(2)).expect("listed");
    assert_eq!(store.path_versions(PATH).len(), 2, "the one before is an older version");
}

#[test]
fn no_name_that_leads_elsewhere_goes_in_or_out() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put(&store, PATH, b"text");
    // one with a separator between two good names is a path of its own
    for (name, why) in HOSTILE_NAMES.iter().filter(|(name, _)| *name != "a/b") {
        let malformed = Some(path_error(PathError::Malformed));
        let path = format!("files/{name}");
        assert_eq!(FileWriter::begin(&store, &path, false).err(), malformed, "{name:?}: {why}");
        assert_eq!(places(&[&path], root.path(), true).err(), malformed, "{name:?}: {why}");
        if let Ok(to) = MaxLen::new(path) {
            let change = EntryChangeOwned { path: Some(DataPathOwned(to)), ..nothing() };
            assert_eq!(edit::set(&store, by(1), PATH, &change).err(), malformed, "{name:?}: {why}");
        }
    }
    for name in GOOD_NAMES {
        let path = format!("files/{name}");
        assert!(FileWriter::begin(&store, &path, false).is_ok(), "{name:?}");
        assert_eq!(places(&[&path], root.path(), true), Ok(vec![root.path().join(name)]));
    }
    let table = FileWriter::begin(&store, "data/gain", false).err();
    assert_eq!(table, Some(path_error(PathError::WrongRoot)));
}

/// A drive that holds all of it.
const ROOMY: Room = Room { free: None, keep: Bytes::new(0), is_let: false };

/// An agent on `connection`.
fn giver(connection: u64) -> Giver {
    Giver { connection, is_person: false }
}

fn part(at: u64, content: &str, is_last: bool) -> NewPartOwned {
    NewPartOwned {
        path: data_path(PATH),
        at: Bytes::new(at),
        content: PartContentOwned::Text(MaxLen::new(content.to_owned()).expect("short")),
        is_last,
        replace: false,
    }
}

#[test]
fn the_parts_of_a_file_come_in_order_from_one_connection() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let puts = Puts::new(&store);
    let next = |next| Err(DataError::Disk { why: DiskError::NotNext { next: Bytes::new(next) } });
    assert_eq!(puts.take(giver(7), by(1), &part(3, "late", false), ROOMY), next(0), "nothing was begun");
    assert_eq!(puts.take(giver(7), by(1), &part(0, "one ", false), ROOMY).expect("taken").next.get(), 4);
    assert_eq!(puts.take(giver(7), by(1), &part(9, "far", false), ROOMY), next(4));
    assert_eq!(
        puts.take(giver(8), by(2), &part(4, "other", true), ROOMY),
        next(0),
        "another connection has a file of its own"
    );
    let taken = puts.take(giver(7), by(1), &part(4, "two", true), ROOMY).expect("whole");
    assert!(taken.entry.is_some());
    assert_eq!(find(&store, PATH).expect("there").len, 7);
    assert_eq!(puts.take(giver(7), by(1), &part(7, "more", true), ROOMY), next(0), "it is over");
}

#[test]
fn a_file_begun_again_starts_anew_and_one_whose_caller_went_is_given_up() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let puts = Puts::new(&store);
    puts.take(giver(7), by(1), &part(0, "wrong", false), ROOMY).expect("taken");
    puts.take(giver(7), by(1), &part(0, "right", false), ROOMY).expect("begun again");
    puts.end_gone(|_| false);
    let gone = puts.take(giver(7), by(1), &part(5, "", true), ROOMY);
    assert_eq!(gone, Err(DataError::Disk { why: DiskError::NotNext { next: Bytes::new(0) } }));
    let of = |n: usize| NewPartOwned { path: data_path(&format!("files/{n}")), ..part(0, "a", false) };
    let begin = |giver, n| puts.take(giver, by(1), &of(n), ROOMY).map(|taken| taken.next.get());
    let full = |max: usize| Err(DataError::Limit { limit: LimitError::TooMany { max: max as u32 } });
    for n in 0..PUTS_MAX {
        let connection = 7 + (n / PUTS_OF_ONE_MAX) as u64;
        assert_eq!(begin(giver(connection), n), Ok(1));
        if n + 1 == PUTS_OF_ONE_MAX {
            assert_eq!(begin(giver(connection), PUTS_MAX), full(PUTS_OF_ONE_MAX), "others have a share too");
        }
    }
    assert_eq!(begin(giver(99), 0), full(PUTS_MAX));
    let person = Giver { connection: 1, is_person: true };
    assert_eq!(begin(person, 0), Ok(1), "a person is never kept out by others");
}

#[test]
fn every_part_of_a_file_says_the_same_of_what_it_replaces() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put(&store, PATH, b"first");
    let puts = Puts::new(&store);
    let over = |at, content: &str, is_last| NewPartOwned { replace: true, ..part(at, content, is_last) };
    puts.take(giver(7), by(1), &over(0, "new", false), ROOMY).expect("begun");
    let other = puts.take(giver(7), by(1), &part(3, " one", true), ROOMY);
    assert_eq!(other, Err(DataError::Disk { why: DiskError::OtherReplace }));
    assert_eq!(find(&store, PATH).expect("there").len, 5, "the one there stays");
    puts.take(giver(7), by(1), &over(3, " one", true), ROOMY).expect("the same as the first");
    assert_eq!(find(&store, PATH).expect("there").len, 7);
}

#[test]
fn what_was_begun_and_not_finished_is_counted_and_what_is_listed_is_not() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let puts = Puts::new(&store);
    let given_up = |of: &Puts| of.given_up().get();
    puts.take(giver(7), by(1), &part(0, "12345", false), ROOMY).expect("begun");
    assert_eq!(given_up(&puts), 0);
    puts.take(giver(7), by(1), &part(0, "123", false), ROOMY).expect("begun again");
    assert_eq!(given_up(&puts), 5);
    puts.end_gone(|_| false);
    assert_eq!(given_up(&puts), 8, "its caller went");
    puts.take(giver(7), by(1), &part(0, "12", true), ROOMY).expect("whole");
    assert_eq!(given_up(&puts), 8, "this one is listed");
}

#[test]
fn a_file_goes_into_the_room_to_keep_only_as_it_was_let() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let puts = Puts::new(&store);
    let tight = Room { free: Some(Bytes::new(4)), keep: Bytes::new(4), is_let: false };
    let refused = puts.take(giver(7), by(1), &part(0, "12", false), tight);
    assert_eq!(refused, Err(DataError::Disk { why: DiskError::NoRoom { keep: Bytes::new(4) } }));
    assert_eq!(puts.may_fill(7, PATH), false);
    puts.take(giver(7), by(1), &part(0, "12", false), Room { is_let: true, ..tight }).expect("let");
    assert_eq!(puts.may_fill(7, PATH), true);
    puts.take(giver(7), by(1), &part(2, "34", true), tight).expect("let for the whole file");
    assert_eq!(puts.may_fill(7, PATH), false, "and for no other");
}

#[test]
fn entries_that_changed_since_they_were_looked_at_stay() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put(&store, "files/a/one", b"1");
    let seen = Removing::of(&store, &["files/a"]);
    assert_eq!(seen.entries.get(), 1);
    assert_eq!(Removing::of(&store, &["files/a"]), seen);
    put(&store, "files/a/two", b"2");
    let changed = edit::remove(&store, by(1), ["files/a"], Some(seen.mark));
    assert_eq!(changed, Err(path_error(PathError::Changed)));
    let mut over = FileWriter::begin(&store, "files/a/two", true).expect("it says replace");
    let seen = Removing::of(&store, &["files/a"]).mark;
    over.write(b"3").expect("written");
    over.finish(by(1)).expect("listed");
    let changed = edit::remove(&store, by(1), ["files/a"], Some(seen));
    assert_eq!(changed, Err(path_error(PathError::Changed)), "another version is another entry");
    let seen = Removing::of(&store, &["files/a"]).mark;
    edit::remove(&store, by(1), ["files/a"], Some(seen)).expect("as it was looked at");
    assert_eq!(find(&store, "files/a/one"), Err(path_error(PathError::NothingThere)));
}

#[cfg(target_os = "linux")]
#[test]
fn a_folder_that_leads_elsewhere_by_now_gets_no_file() {
    let root = tempfile::tempdir().expect("scratch");
    let real = root.path().canonicalize().expect("there");
    let store = store(&real);
    put(&store, PATH, b"text");
    let (to, elsewhere) = (real.join("out"), real.join("elsewhere"));
    std::fs::create_dir_all(&to).expect("a folder");
    std::fs::create_dir_all(&elsewhere).expect("a folder");
    let taking = || Taking::new(&store, &[PATH], vec![to.join("notes.md")], false).expect("a file").fixed();
    let (before, after) = (taking(), taking());
    before.write(&mut |_| ControlFlow::Continue(())).expect("written");
    assert_eq!(names(&to), ["notes.md"]);
    std::fs::rename(&to, real.join("moved")).expect("moved");
    std::os::unix::fs::symlink(&elsewhere, &to).expect("a link");
    assert!(matches!(after.write(&mut |_| ControlFlow::Continue(())), Err(NotOut::Disk(_))));
    assert_eq!(names(&elsewhere), Vec::<String>::new());
}

#[test]
fn a_large_file_is_read_from_start_to_end_in_replies_of_a_bounded_size() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let all: Vec<u8> = (0..1_300_000_u32).map(|n| (n * 7 % 251) as u8).collect();
    put(&store, PATH, &all);
    let reads = Reads::default();
    let (mut found, mut wanted) = (Vec::new(), Some(PartWanted::BytesFrom(Bytes::new(0))));
    while let Some(next) = wanted {
        let part = read(&store, &reads, next).expect("readable");
        assert!(json_len(&part) <= DATA_REPLY_MAX);
        assert!(!bytes(&part).is_empty(), "each part brings some");
        found.extend_from_slice(bytes(&part));
        assert_eq!(part.left_out.get(), (all.len() - found.len()) as u64);
        wanted = part.next;
    }
    assert!(found == all, "every byte once");
    let past = read(&store, &reads, PartWanted::BytesFrom(Bytes::new(u64::MAX))).expect("no error");
    assert_eq!((bytes(&past).len(), past.next), (0, None));
    assert_eq!(read(&store, &reads, lines(0, 1)), Err(DataError::Disk { why: DiskError::NoText }));
}

#[test]
fn any_line_of_a_long_text_is_found_and_the_next_one_follows() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let line = |n: u64| format!("line {n} \u{fc}ber \u{6e2c}\n");
    let all: String = (0..90_000).map(line).collect();
    put(&store, PATH, all.as_bytes());
    for reads in [Reads::default(), Reads::default()] {
        for n in [70_000, 0, 1023, 1024, 1025, 89_999, 45_000] {
            let two = read(&store, &reads, lines(n, 2)).expect("readable");
            let after = if n < 89_999 { line(n + 1) } else { String::new() };
            assert_eq!(text(&two), line(n) + &after);
            assert_eq!(two.next, (n < 89_998).then(|| lines(n + 2, 2)));
        }
        let past = read(&store, &reads, lines(90_000, 5)).expect("no error");
        assert_eq!((text(&past), past.next), ("", None));
    }
}

#[test]
fn a_line_longer_than_a_reply_goes_on_by_its_bytes() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let long = "\u{6e2c}\"".repeat(60_000);
    put(&store, PATH, format!("short\n{long}\nend").as_bytes());
    let reads = Reads::default();
    let first = read(&store, &reads, lines(0, 9)).expect("readable");
    assert_eq!((text(&first), first.next), ("short\n", Some(lines(1, 9))));
    let cut = read(&store, &reads, lines(1, 9)).expect("readable");
    assert!(json_len(&cut) <= DATA_REPLY_MAX);
    assert!(long.starts_with(text(&cut)) && !text(&cut).is_empty(), "cut at the end of a character");
    assert_eq!(cut.next, Some(PartWanted::BytesFrom(Bytes::new(6 + text(&cut).len() as u64))));
    let end = read(&store, &reads, lines(2, 9)).expect("readable");
    assert_eq!((text(&end), end.next), ("end", None));
}

#[test]
fn the_first_bytes_say_what_a_file_is() {
    assert_eq!(media_type("notes.txt", b"\x89PNG\r\n\x1a\n...."), "image/png");
    assert_eq!(media_type("photo.png", b"no picture"), "text/plain");
    assert_eq!(media_type("Table.CSV", b"a,b\n1,2\n"), "text/csv");
    assert_eq!(media_type("notes.md", b"a\0b"), "application/octet-stream");
    assert_eq!(media_type("empty", b""), "text/plain");
}

fn nothing() -> EntryChangeOwned {
    EntryChangeOwned { path: None, note: None, conditions: None, limits: None }
}

fn moved(to: &str) -> EntryChangeOwned {
    EntryChangeOwned { path: Some(data_path(to)), ..nothing() }
}

#[test]
fn a_folder_moves_with_all_it_holds_and_comes_back_by_one_undo() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    for path in ["files/a/one", "files/a/b/two", "files/ab", "files/c/one"] {
        put(&store, path, path.as_bytes());
    }
    let set = |path, to| edit::set(&store, by(2), path, &moved(to));
    assert_eq!(set("files/a", "files/c"), Err(path_error(PathError::Taken)), "nothing goes over what is there");
    assert_eq!(set("files/a", "data/a"), Err(path_error(PathError::WrongRoot)));
    assert_eq!(set("files/no", "files/d"), Err(path_error(PathError::NothingThere)));
    assert_eq!(edit::set(&store, by(2), "files/a", &nothing()), Ok(None), "nothing to change");
    set("files/a", "files/d").expect("moved").expect("an entry");
    let there = |path| find(&store, path).is_ok();
    assert_eq!(["files/d/one", "files/d/b/two", "files/a/one", "files/ab"].map(there), [true, true, false, true]);
    assert_eq!(
        edit::makers(&store, "files/d"),
        [StoreActor(1), StoreActor(2)].into(),
        "who put it and who moved it"
    );
    store.undo_as(by(2)).expect("taken back");
    assert_eq!(["files/d/one", "files/a/one", "files/a/b/two"].map(there), [false, true, true]);
}

#[test]
fn a_file_has_no_note_and_says_so() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put(&store, PATH, b"text");
    let note = MaxLen::new("a note".to_owned()).expect("short");
    let noted = edit::set(&store, by(1), PATH, &EntryChangeOwned { note: Some(note), ..moved("files/b") });
    assert_eq!(noted, Err(DataError::Table { why: TableError::OtherKind }));
    assert!(find(&store, PATH).is_ok(), "and it is not moved either");
}

#[test]
fn entries_and_folders_are_removed_in_one_step() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    for path in ["files/a/one", "files/a/two", "files/b", "files/c"] {
        put(&store, path, b"text");
    }
    let there = |path| find(&store, path).is_ok();
    assert_eq!(edit::remove(&store, by(1), ["files/b", "files/no"], None), Err(path_error(PathError::NothingThere)));
    assert!(there("files/b"), "none goes when one is not there");
    edit::remove(&store, by(1), ["files/a", "files/a/one", "files/b"], None)
        .expect("removed")
        .expect("an entry");
    assert_eq!(["files/a/one", "files/a/two", "files/b", "files/c"].map(there), [false, false, false, true]);
    store.undo_as(by(1)).expect("taken back");
    assert_eq!(["files/a/one", "files/a/two", "files/b"].map(there), [true; 3]);
}

fn go(_done: Bytes<u64>) -> ControlFlow<()> {
    ControlFlow::Continue(())
}

/// The names in `folder`, sorted.
fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).expect("a folder");
    let mut names: Vec<String> = entries.map(|entry| entry.expect("read").file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn a_file_there_stays_without_replace_and_nothing_half_is_left() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let out = root.path().join("out");
    put(&store, "files/a", b"new a");
    put(&store, "files/b", b"new b");
    let blob = |path| find(&store, path).expect("there");
    let files = [(blob("files/a"), out.join("a")), (blob("files/b"), out.join("b"))];
    std::fs::create_dir(&out).expect("a folder");
    std::fs::write(out.join("a"), "old").expect("a file");
    let refused = write_out(&store, &files, false, &mut go).expect_err("one is there");
    assert_eq!(refused.data_error(), DataError::Disk { why: DiskError::Exists });
    assert_eq!((names(&out), std::fs::read(out.join("a")).expect("kept")), (vec!["a".to_owned()], b"old".to_vec()));
    let stopped = write_out(&store, &files, true, &mut |_| ControlFlow::Break(()));
    assert!(matches!(stopped, Err(NotOut::Stopped)), "{stopped:?}");
    assert_eq!((names(&out), std::fs::read(out.join("a")).expect("kept")), (vec!["a".to_owned()], b"old".to_vec()));
    write_out(&store, &files, true, &mut go).expect("it says replace");
    assert_eq!(names(&out), ["a", "b"]);
    assert_eq!(std::fs::read(out.join("a")).expect("written"), b"new a");
}

#[cfg(unix)]
#[test]
fn a_link_at_the_place_of_a_file_is_never_written_through() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put(&store, "files/a", b"new");
    let (out, other) = (root.path().join("out"), root.path().join("other"));
    std::fs::create_dir(&out).expect("a folder");
    std::fs::write(&other, "kept").expect("a file");
    let files = [(find(&store, "files/a").expect("there"), out.join("a"))];
    for target in [&other, &root.path().join("nowhere")] {
        std::os::unix::fs::symlink(target, out.join("a")).expect("a link");
        write_out(&store, &files, false, &mut go).expect_err("the link is there");
        write_out(&store, &files, true, &mut go).expect("it says replace");
        assert!(
            !out.join("a").symlink_metadata().expect("there").is_symlink(),
            "the file took the place of the link"
        );
        std::fs::remove_file(out.join("a")).expect("removed");
    }
    assert_eq!(std::fs::read(&other).expect("kept"), b"kept");
    assert!(!root.path().join("nowhere").exists());
}

#[test]
fn two_names_a_drive_may_take_for_one_never_write_over_each_other() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put(&store, "files/a", b"first");
    put(&store, "files/b/a", b"second");
    let exists = Err(DataError::Disk { why: DiskError::Exists });
    assert_eq!(places(&["files/a", "files/b/a"], root.path(), true), exists);
    assert_eq!(places(&["files/a", "files/c"], &root.path().join("x"), false), exists, "two into one file");
    let place = root.path().join("a");
    let blob = |path| find(&store, path).expect("there");
    let same = [(blob("files/a"), place.clone()), (blob("files/b/a"), place.clone())];
    let refused = write_out(&store, &same, true, &mut go).expect_err("the first is there");
    assert!(matches!(refused, NotOut::Place(_, _, 1)), "{refused:?}");
    assert_eq!(std::fs::read(place).expect("written"), b"first");
}

#[test]
fn the_room_to_keep_is_kept() {
    let bytes = Bytes::new;
    assert_eq!(room(Some(bytes(10)), bytes(6), bytes(4)), Ok(()));
    let full = DataError::Disk { why: DiskError::NoRoom { keep: bytes(6) } };
    assert_eq!(room(Some(bytes(10)), bytes(6), bytes(5)), Err(full));
    assert_eq!(room(Some(bytes(10)), bytes(u64::MAX), bytes(5)).is_err(), true);
    assert_eq!(room(None, bytes(6), bytes(5)), Ok(()), "a system that does not say refuses nothing");
}
