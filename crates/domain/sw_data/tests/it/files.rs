//! Files put in, read, changed, removed and taken out.

use core::ops::ControlFlow;
use eventfull_core::{Actor, ActorId as StoreActor};
use eventfull_store::{Store, StoreOptions};
use std::path::Path;
use std::sync::Arc;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, LimitError};
use sw_data::disk::{NotOut, Taking, Weighs, places, room, write_out};
use sw_data::edit;
use sw_data::files::{FileWriter, Giver, Leave, PUTS_MAX, PUTS_OF_ONE_MAX, PartSize, Puts, Reads, Room, find, media_type};
use sw_data::fixtures::{GOOD_NAMES, HOSTILE_NAMES};
use sw_data::seen::{Let, Lying, outermost};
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
    file.finish(by(1), None).expect("listed");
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
    file.finish(by(1), None).expect("listed");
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
    assert_eq!(slow.finish(by(2), None), Err(path_error(PathError::Taken)));
    assert!(matches!(FileWriter::begin(&store, PATH, false), Err(DataError::Path { why: PathError::Taken })));
    assert_eq!(find(&store, PATH), Ok(kept));
    let mut over = FileWriter::begin(&store, PATH, true).expect("it says replace");
    over.write(b"second").expect("written");
    over.finish(by(2), None).expect("listed");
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
            assert_eq!(edit::set(&store, by(1), (PATH, None), &change).err(), malformed, "{name:?}: {why}");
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
const ROOMY: Room = Room { free: None, keep: Bytes::new(0) };

/// Nobody was asked.
const FREE: Leave = Leave { lets: Let { is_large: false, fills: false }, over: None };

fn let_in(is_large: bool, fills: bool) -> Leave {
    Leave { lets: Let { is_large, fills }, over: None }
}

/// An agent on `connection`, each another one.
fn giver(connection: u64) -> Giver {
    Giver { connection, actor: StoreActor(connection), is_person: false }
}

fn part(at: u64, content: &str, is_last: bool) -> NewPartOwned {
    NewPartOwned {
        path: data_path(PATH),
        at: Bytes::new(at),
        content: PartContentOwned::Text(MaxLen::new(content.to_owned()).expect("short")),
        is_last,
        replace: false,
        whole: None,
    }
}

#[test]
fn the_parts_of_a_file_come_in_order_from_one_connection() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let puts = Puts::new(&store);
    let next = |next| Err(DataError::Disk { why: DiskError::NotNext { next: Bytes::new(next) } });
    assert_eq!(puts.take(giver(7), by(1), &part(3, "late", false), ROOMY, FREE), next(0), "nothing was begun");
    assert_eq!(puts.take(giver(7), by(1), &part(0, "one ", false), ROOMY, FREE).expect("taken").next.get(), 4);
    assert_eq!(puts.take(giver(7), by(1), &part(9, "far", false), ROOMY, FREE), next(4));
    assert_eq!(
        puts.take(giver(8), by(2), &part(4, "other", true), ROOMY, FREE),
        next(0),
        "another connection has a file of its own"
    );
    let taken = puts.take(giver(7), by(1), &part(4, "two", true), ROOMY, FREE).expect("whole");
    assert!(taken.entry.is_some());
    assert_eq!(find(&store, PATH).expect("there").len, 7);
    assert_eq!(puts.take(giver(7), by(1), &part(7, "more", true), ROOMY, FREE), next(0), "it is over");
}

#[test]
fn a_file_begun_again_starts_anew_and_one_whose_caller_went_is_given_up() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    let puts = Puts::new(&store);
    puts.take(giver(7), by(1), &part(0, "wrong", false), ROOMY, FREE).expect("taken");
    puts.take(giver(7), by(1), &part(0, "right", false), ROOMY, FREE).expect("begun again");
    puts.end_gone(|_| false);
    let gone = puts.take(giver(7), by(1), &part(5, "", true), ROOMY, FREE);
    assert_eq!(gone, Err(DataError::Disk { why: DiskError::NotNext { next: Bytes::new(0) } }));
    let of = |n: usize| NewPartOwned { path: data_path(&format!("files/{n}")), ..part(0, "a", false) };
    let begin = |giver, n| puts.take(giver, by(1), &of(n), ROOMY, FREE).map(|taken| taken.next.get());
    let full = |max: usize| Err(DataError::Limit { limit: LimitError::TooMany { max: max as u32 } });
    for n in 0..PUTS_MAX {
        let connection = 7 + (n / PUTS_OF_ONE_MAX) as u64;
        assert_eq!(begin(giver(connection), n), Ok(1));
        if n + 1 == PUTS_OF_ONE_MAX {
            assert_eq!(begin(giver(connection), PUTS_MAX), full(PUTS_OF_ONE_MAX), "others have a share too");
        }
    }
    assert_eq!(begin(giver(99), 0), full(PUTS_MAX));
    let person = Giver { is_person: true, ..giver(1) };
    assert_eq!(begin(person, 0), Ok(1), "a person is never kept out by others");
}

#[test]
fn every_part_of_a_file_says_the_same_of_what_it_replaces() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put(&store, PATH, b"first");
    let puts = Puts::new(&store);
    let over = |at, content: &str, is_last| NewPartOwned { replace: true, ..part(at, content, is_last) };
    puts.take(giver(7), by(1), &over(0, "new", false), ROOMY, FREE).expect("begun");
    let other = puts.take(giver(7), by(1), &part(3, " one", true), ROOMY, FREE);
    assert_eq!(other, Err(DataError::Disk { why: DiskError::OtherReplace }));
    assert_eq!(find(&store, PATH).expect("there").len, 5, "the one there stays");
    puts.take(giver(7), by(1), &over(3, " one", true), ROOMY, FREE).expect("the same as the first");
    assert_eq!(find(&store, PATH).expect("there").len, 7);
}

/// What `puts` weigh for a part of so many bytes `adds` at `at` of the file at `path`, against a limit of 6 bytes.
fn weigh(puts: &Puts, giver: Giver, (path, at, adds): (&str, u64, u64)) -> (u64, bool) {
    let size = PartSize { at: Bytes::new(at), adds: Bytes::new(adds), whole: None };
    let weighed = puts.weigh(giver, (path, size), ROOMY, Bytes::new(6));
    (weighed.others.get(), weighed.is_large)
}

#[test]
fn what_a_giver_gave_and_nobody_was_asked_about_counts_until_it_is_listed() {
    let root = tempfile::tempdir().expect("scratch");
    let puts = Puts::new(&store(root.path()));
    let to = |path: &str, at, content: &str, is_last| NewPartOwned { path: data_path(path), ..part(at, content, is_last) };
    let give = |part, leave| puts.take(giver(7), by(1), &part, ROOMY, leave).expect("taken");
    give(to(PATH, 0, "1234", false), FREE);
    assert_eq!(weigh(&puts, giver(7), (PATH, 4, 2)), (0, false), "the file itself is no other");
    assert_eq!(weigh(&puts, giver(7), ("files/b", 0, 2)), (4, false), "an open file counts");
    assert_eq!(weigh(&puts, giver(7), ("files/b", 0, 3)), (4, true));
    assert_eq!(weigh(&puts, giver(8), ("files/b", 0, 6)), (0, false), "nothing of it is another's");
    give(to(PATH, 0, "12", false), FREE);
    assert_eq!(weigh(&puts, giver(7), (PATH, 2, 1)), (4, true), "what was given up counts");
    give(to(PATH, 2, "3", true), FREE);
    assert_eq!(weigh(&puts, giver(7), ("files/b", 0, 1)), (4, false), "what is listed does not");
    puts.end_gone(|_| false);
    assert_eq!(weigh(&puts, giver(7), ("files/b", 0, 3)), (4, true), "nor does it go with a connection");
}

#[test]
fn a_yes_counts_for_the_whole_file_and_for_what_its_giver_gave_before() {
    let root = tempfile::tempdir().expect("scratch");
    let puts = Puts::new(&store(root.path()));
    let to = |path: &str, at, content: &str| NewPartOwned { path: data_path(path), ..part(at, content, false) };
    let give = |part, leave| puts.take(giver(7), by(1), &part, ROOMY, leave).expect("taken");
    give(to("files/open", 0, "12345"), FREE);
    give(to(PATH, 0, "12"), let_in(true, false));
    assert_eq!(weigh(&puts, giver(7), (PATH, 2, 1 << 40)), (0, false), "all of the file is let");
    give(to(PATH, 2, "3456789"), FREE);
    assert_eq!(
        weigh(&puts, giver(7), ("files/new", 0, 6)),
        (0, false),
        "its bytes were asked about, and the five before"
    );
    assert_eq!(weigh(&puts, giver(7), ("files/open", 5, 1)), (0, false));
    assert_eq!(weigh(&puts, giver(7), ("files/open", 5, 2)), (0, true), "that file alone is too large");
    give(to("files/open", 5, "6"), FREE);
    assert_eq!(weigh(&puts, giver(7), ("files/new", 0, 6)), (1, true), "what came since counts anew");
}

#[test]
fn a_file_goes_into_the_room_to_keep_only_as_it_was_let() {
    let root = tempfile::tempdir().expect("scratch");
    let puts = Puts::new(&store(root.path()));
    let tight = |free| Room { free: Some(Bytes::new(free)), keep: Bytes::new(8) };
    let give = |at, content: &str, room, leave| puts.take(giver(7), by(1), &part(at, content, false), room, leave).map(|_| ());
    let full = |keep| Err(DataError::Disk { why: DiskError::NoRoom { keep: Bytes::new(keep) } });
    assert_eq!(give(0, "12", tight(8), FREE), full(8));
    assert_eq!(give(0, "12", tight(8), let_in(false, true)), Ok(()));
    assert_eq!(give(2, "34", tight(6), FREE), Ok(()), "to half of what was free");
    assert_eq!(give(4, "5", tight(4), FREE), full(8), "then the person is asked again");
    assert_eq!(give(4, "56789", tight(4), let_in(false, true)), full(0), "no yes makes room that is not there");
    assert_eq!(give(4, "567", tight(4), let_in(false, true)), Ok(()));
    assert_eq!(give(0, "12", tight(8), FREE), full(8), "a file begun anew is another");
}

#[test]
fn a_file_is_as_large_as_its_first_part_says() {
    let root = tempfile::tempdir().expect("scratch");
    let puts = Puts::new(&store(root.path()));
    let of = |at, content: &str, is_last, whole: Option<u64>| NewPartOwned { whole: whole.map(Bytes::new), ..part(at, content, is_last) };
    let room = Room { free: Some(Bytes::new(9)), keep: Bytes::new(5) };
    let give = |part: NewPartOwned, leave| puts.take(giver(7), by(1), &part, room, leave).map(|taken| taken.entry.is_some());
    let other = Err(DataError::Disk { why: DiskError::OtherSize });
    let full = Err(DataError::Disk { why: DiskError::NoRoom { keep: Bytes::new(5) } });
    assert_eq!(give(of(0, "12", false, Some(6)), FREE), full, "all of it is to fit");
    let size = PartSize {
        at: Bytes::new(0),
        adds: Bytes::new(2),
        whole: Some(Bytes::new(6)),
    };
    let weighed = puts.weigh(giver(7), (PATH, size), room, Bytes::new(4));
    assert_eq!((weighed.size.get(), weighed.is_whole, weighed.is_large, weighed.fills), (6, true, true, true));
    assert_eq!(give(of(0, "1234567", false, Some(6)), let_in(true, true)), other);
    assert_eq!(give(of(0, "12", false, Some(6)), let_in(true, true)), Ok(false));
    assert_eq!(give(of(2, "34567", false, None), FREE), other, "more than it said");
    assert_eq!(give(of(2, "34", true, None), FREE), other, "less than it said");
    assert_eq!(give(of(2, "34", false, Some(7)), FREE), other, "it says something else");
    assert_eq!(give(of(2, "34", false, Some(6)), FREE), Ok(false));
    assert_eq!(give(of(4, "56", true, None), FREE), Ok(true), "nothing was asked again");
    assert_eq!(give(of(0, "12", false, None), FREE), Err(path_error(PathError::Taken)));
}

#[test]
fn a_path_named_again_or_in_another_counts_once() {
    let paths = ["files/b/one", "files/a", "files/b", "files/a", "files/a-b", "files/a/two/x"];
    assert_eq!(outermost(&paths), ["files/a", "files/b", "files/a-b"]);
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    for path in ["files/a/one", "files/a/two/x", "files/b"] {
        put(&store, path, b"x");
    }
    let once = Lying::at(&store, &["files/a", "files/b"]);
    assert_eq!(once.entries.get(), 3);
    let twice = ["files/a", "files/a/one", "files/b", "files/a"];
    assert_eq!(Lying::at(&store, &twice), once);
    let nothing = edit::remove(&store, by(1), ["files/a", "files/a/none"], None);
    assert_eq!(nothing, Err(path_error(PathError::NothingThere)));
    edit::remove(&store, by(1), twice, Some(once.mark)).expect("removed");
    assert_eq!(find(&store, "files/a/one"), Err(path_error(PathError::NothingThere)));
}

#[test]
fn an_entry_is_replaced_and_changed_only_as_it_was_seen() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put(&store, PATH, b"old");
    let seen = || Some(Lying::at(&store, &[PATH]).mark);
    let over = |content: &[u8], seen| {
        let mut file = FileWriter::begin(&store, PATH, true).expect("it says replace");
        file.write(content).expect("written");
        file.finish(by(1), seen).map(|_| ())
    };
    let before = seen();
    over(b"newer", None).expect("nobody was asked");
    let changed = Err(path_error(PathError::Changed));
    assert_eq!(over(b"other", before), changed);
    let moved = EntryChangeOwned { path: Some(data_path("files/b")), ..nothing() };
    assert_eq!(edit::set(&store, by(1), (PATH, before), &moved).map(|_| ()), changed);
    assert_eq!(find(&store, PATH).expect("there").len, 5);
    over(b"others", seen()).expect("as it was seen");
    edit::set(&store, by(1), (PATH, seen()), &moved).expect("as it was seen");
    assert_eq!(find(&store, "files/b").expect("there").len, 6);
}

#[test]
fn a_file_is_written_over_only_as_it_lay_there_when_looked_at() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put(&store, PATH, b"text");
    let place = root.path().join("out.md");
    let taking = || Taking::new(&store, &[PATH], vec![place.clone()], true).expect("it says replace");
    let write = |taking: &Taking| taking.write(&mut |_| ControlFlow::Continue(()));
    let (free, again) = (taking(), taking());
    assert_eq!(free.mark(&[PATH]), again.mark(&[PATH]));
    std::fs::write(&place, "theirs").expect("written");
    assert!(matches!(write(&free), Err(NotOut::Place(..))), "nothing was there");
    let there = taking();
    assert_ne!(there.mark(&[PATH]), free.mark(&[PATH]));
    std::fs::write(&place, "theirs, longer").expect("written");
    assert!(matches!(write(&there), Err(NotOut::Place(..))), "it changed");
    assert_eq!(std::fs::read(&place).expect("kept"), b"theirs, longer");
    assert_eq!(names(root.path()), ["out.md", "p.wwt"], "nothing half is left");
    write(&taking()).expect("as it lies there");
    assert_eq!(std::fs::read(&place).expect("written"), b"text");
}

#[test]
fn entries_that_changed_since_they_were_looked_at_stay() {
    let root = tempfile::tempdir().expect("scratch");
    let store = store(root.path());
    put(&store, "files/a/one", b"1");
    let seen = Lying::at(&store, &["files/a"]);
    assert_eq!(seen.entries.get(), 1);
    assert_eq!(Lying::at(&store, &["files/a"]), seen);
    put(&store, "files/a/two", b"2");
    let changed = edit::remove(&store, by(1), ["files/a"], Some(seen.mark));
    assert_eq!(changed, Err(path_error(PathError::Changed)));
    let mut over = FileWriter::begin(&store, "files/a/two", true).expect("it says replace");
    let seen = Lying::at(&store, &["files/a"]).mark;
    over.write(b"3").expect("written");
    over.finish(by(1), None).expect("listed");
    let changed = edit::remove(&store, by(1), ["files/a"], Some(seen));
    assert_eq!(changed, Err(path_error(PathError::Changed)), "another version is another entry");
    let seen = Lying::at(&store, &["files/a"]).mark;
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
    let set = |path, to| edit::set(&store, by(2), (path, None), &moved(to));
    assert_eq!(set("files/a", "files/c"), Err(path_error(PathError::Taken)), "nothing goes over what is there");
    assert_eq!(set("files/a", "data/a"), Err(path_error(PathError::WrongRoot)));
    assert_eq!(set("files/no", "files/d"), Err(path_error(PathError::NothingThere)));
    assert_eq!(edit::set(&store, by(2), ("files/a", None), &nothing()), Ok(None), "nothing to change");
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
    let noted = edit::set(&store, by(1), (PATH, None), &EntryChangeOwned { note: Some(note), ..moved("files/b") });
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

#[test]
fn what_is_taken_in_is_asked_for_by_its_size_and_by_what_it_leaves() {
    let weighs = |size: u64, free: Option<u64>| Weighs {
        size: Bytes::new(size),
        free: free.map(Bytes::new),
        ask_above: Bytes::new(100),
        keep_free: Bytes::new(50),
    };
    assert!(!weighs(100, Some(150)).asks(), "both limits are met");
    assert!(weighs(101, Some(1_000)).is_large());
    assert!(!weighs(101, Some(1_000)).fills());
    assert!(weighs(10, Some(59)).fills());
    assert_eq!(weighs(10, Some(10)).lacks(), None);
    assert_eq!(weighs(10, Some(7)).lacks(), Some(Bytes::new(3)));
    assert_eq!(weighs(10, Some(7)).left(), Some(Bytes::new(0)));
    let untold = weighs(10, None);
    assert!(!untold.asks() && untold.lacks().is_none(), "a system that does not tell refuses nothing");
}
