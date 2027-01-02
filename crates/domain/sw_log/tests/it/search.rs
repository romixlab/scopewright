//! The firmware file of a device found in folders of this PC: made files in scratch folders, never those of the host.

use futures_lite::future::block_on;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use sw_log::build_id::BuildId;
use sw_log::fixture::elf;
use sw_log::off_thread;
use sw_log::opened::{Origin, Problem};
use sw_log::search::{FILES_MAX, PLACES_MAX, Roots, Search, System};
use wire_weaver::prelude::MaxLen;
use ww_log::{DefmtEncoding, DefmtInfoOwned};

/// The build the device runs.
const BUILD: [u8; 20] = [0xa7; 20];

/// Scratch folders in the place of the person's, and the places of a search in them.
struct Pc {
    scratch: tempfile::TempDir,
    roots: Roots,
}

impl Pc {
    fn new() -> Self {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let home = scratch.path().join("home");
        let roots = Roots {
            variable: None,
            settings: Some(home.join("config.toml")),
            cache: Some(home.join("cache")),
            home: Some(home),
        };
        fs::create_dir_all(scratch.path().join("home/cache")).expect("the folders");
        Self { scratch, roots }
    }

    /// The folder `name`, made.
    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.scratch.path().join(name);
        fs::create_dir_all(&folder).expect("a folder");
        folder
    }

    fn write(&self, path: &str, bytes: &[u8]) -> PathBuf {
        let path = self.scratch.path().join(path);
        fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
        fs::write(&path, bytes).expect("the file is written");
        path
    }

    /// `WW_ELF_PATH` names `paths`.
    fn with_variable(mut self, paths: &[PathBuf]) -> Self {
        self.roots.variable = Some(std::env::join_paths(paths).expect("paths without the separator"));
        self
    }

    fn search(&self) -> Search {
        self.roots.search(&info(&BUILD))
    }
}

fn info(build_id: &[u8]) -> DefmtInfoOwned {
    DefmtInfoOwned {
        encoding: DefmtEncoding::Raw,
        build_id: MaxLen::new(build_id.to_vec()).expect("a short build id"),
    }
}

/// The firmware file of the build `build_id`.
fn file(build_id: &[u8]) -> Vec<u8> {
    elf(build_id, "raw", &[("defmt_info", "up")]).expect("the file is made")
}

fn cached_name() -> String {
    format!("{}.elf", "a7".repeat(20))
}

/// Where the file was found, with no problem on the way.
fn found(search: Search) -> (Origin, PathBuf) {
    assert!(search.problems.is_empty(), "{:?}", search.problems);
    let opened = search.opened.expect("the file is found");
    (opened.origin, opened.path.expect("it lies on this PC"))
}

#[test]
fn the_places_are_looked_at_in_their_order() {
    let pc = Pc::new();
    let cached = pc.write(&format!("home/cache/{}", cached_name()), &file(&BUILD));
    assert_eq!(found(pc.search()), (Origin::Cache, cached));
    // a name of its own, in a folder of the settings under the home folder
    let synced = pc.write("home/sync/app.elf", &file(&BUILD));
    pc.write("home/config.toml", b"[elf]\ndirs = [\"~/sync\"]\n[other]\nkey = 1\n");
    assert_eq!(found(pc.search()), (Origin::Configured, synced));
    let built = pc.write("target/firmware", &file(&BUILD));
    let folder = pc.folder("target");
    let pc = pc.with_variable(&[folder]);
    assert_eq!(found(pc.search()), (Origin::Variable, built.clone()));
    // the variable may name the file itself
    let pc = pc.with_variable(std::slice::from_ref(&built));
    assert_eq!(found(pc.search()), (Origin::Variable, built));
}

#[test]
fn a_file_of_another_build_is_passed_over() {
    let pc = Pc::new();
    pc.write("a/old.elf", &file(&[1; 20]));
    pc.write("a/none.elf", &file(&[]));
    let right = pc.write("a/z.elf", &file(&BUILD));
    let other = pc.write("b/other.elf", &file(&[2; 20]));
    let folder = pc.folder("a");
    let pc = pc.with_variable(&[other, folder]);
    assert_eq!(found(pc.search()), (Origin::Variable, right));
}

#[test]
fn a_file_with_the_name_of_the_build_and_another_inside_is_told_and_not_used() {
    let pc = Pc::new();
    let wrong = pc.write(&format!("home/cache/{}", cached_name()), &file(&[1; 20]));
    let search = pc.search();
    assert!(search.opened.is_none());
    let [problem @ Problem::Unfit { path, .. }] = &search.problems[..] else {
        panic!("one file does not fit: {:?}", search.problems)
    };
    assert_eq!(*path, wrong);
    assert!(
        problem.to_string().ends_with("is not used: The device runs another build than this file."),
        "{problem}"
    );
}

#[test]
fn a_copy_of_the_build_without_the_log_does_not_hide_the_file() {
    let pc = Pc::new();
    // another encoding than the device's: the build is right, and the file does not read its log
    let copy = elf(&BUILD, "rzcobs", &[("defmt_info", "up")]).expect("the file is made");
    for name in ["a", "b", "y", "z"] {
        pc.write(&format!("out/{name}"), &copy);
    }
    let folder = pc.folder("out");
    let pc = pc.with_variable(&[folder]);
    let search = pc.search();
    assert!(search.opened.is_none());
    assert!(matches!(&search.problems[..], [Problem::Unfit { .. }]), "told once: {:?}", search.problems);
    let right = pc.write("out/m", &file(&BUILD));
    assert_eq!(found(pc.search()), (Origin::Variable, right));
}

#[test]
fn a_device_without_a_build_id_gets_no_file() {
    let pc = Pc::new();
    let folder = pc.folder("a");
    pc.write("a/none.elf", &file(&[]));
    let pc = pc.with_variable(&[folder]);
    let search = pc.roots.search(&info(&[]));
    assert!(search.opened.is_none());
    assert!(search.problems.is_empty(), "{:?}", search.problems);
}

#[test]
fn a_search_stops_at_the_most_files_of_a_folder_and_says_where() {
    let pc = Pc::new();
    let many = pc.folder("many");
    for number in 0..=FILES_MAX.get() {
        fs::write(many.join(format!("{number}.txt")), b"").expect("a file");
    }
    // the next place is still looked at
    let right = pc.write("next/app", &file(&BUILD));
    let next = pc.folder("next");
    let pc = pc.with_variable(&[many.clone(), next]);
    let search = pc.search();
    assert_eq!(search.opened.and_then(|opened| opened.path), Some(right));
    let [problem @ Problem::TooManyFiles { folder }] = &search.problems[..] else {
        panic!("one folder is too full: {:?}", search.problems)
    };
    assert_eq!(*folder, many);
    assert!(problem.to_string().contains("the search stopped there"), "{problem}");
    // a file called by the build id is found in the fullest folder
    fs::write(many.join(cached_name()), file(&BUILD)).expect("the file");
    assert_eq!(found(pc.search()), (Origin::Variable, many.join(cached_name())));
}

#[test]
fn a_search_stops_at_the_most_places() {
    let pc = Pc::new();
    let empty = pc.folder("empty");
    let mut places = vec![empty; PLACES_MAX.get() as usize];
    let last = pc.write("last/app", &file(&BUILD));
    places.push(last.clone());
    let search = pc.with_variable(&places).search();
    assert!(search.opened.is_none());
    assert!(
        matches!(&search.problems[..], [Problem::TooManyPlaces { from }] if *from == last),
        "{:?}",
        search.problems
    );
}

#[test]
fn a_named_place_that_is_gone_is_told_and_a_missing_cache_is_not() {
    let pc = Pc::new();
    let gone = pc.scratch.path().join("gone");
    let mut pc = pc.with_variable(std::slice::from_ref(&gone));
    pc.roots.cache = Some(pc.scratch.path().join("no cache"));
    let search = pc.search();
    assert!(
        matches!(&search.problems[..], [Problem::Unreadable { path, .. }] if *path == gone),
        "{:?}",
        search.problems
    );
}

#[test]
fn settings_that_do_not_read_are_told_and_the_cache_is_still_looked_at() {
    for text in [
        &b"[elf\n"[..],
        &b"[elf]\ndirs = 3\n"[..],
        &[0xff, 0xfe][..],
        &vec![b' '; (1 << 20) + 1][..],
    ] {
        let pc = Pc::new();
        pc.write("home/config.toml", text);
        pc.write(&format!("home/cache/{}", cached_name()), &file(&BUILD));
        let search = pc.search();
        assert!(matches!(&search.problems[..], [Problem::Settings { .. }]), "{:?}", search.problems);
        assert_eq!(search.opened.map(|opened| opened.origin), Some(Origin::Cache));
    }
}

#[test]
fn a_file_cut_at_any_length_or_with_a_broken_byte_is_no_panic() {
    let pc = Pc::new();
    let whole = file(&BUILD);
    let folder = pc.folder("broken");
    let path = folder.join(cached_name());
    let pc = pc.with_variable(&[folder.clone(), path.clone()]);
    for length in 0..whole.len() {
        fs::write(&path, &whole[..length]).expect("the file");
        drop(pc.search());
    }
    for at in 0..whole.len() {
        let mut broken = whole.clone();
        broken[at] = 0xff;
        fs::write(&path, &broken).expect("the file");
        drop(pc.search());
    }
}

#[test]
fn a_kept_file_is_found_by_the_next_search() {
    let mut pc = Pc::new();
    pc.roots.cache = Some(pc.scratch.path().join("new/cache"));
    let id = BuildId::of(&BUILD).expect("a build id");
    let kept = pc.roots.keep(&id, &file(&BUILD)).expect("it is kept");
    assert_eq!(kept, pc.scratch.path().join("new/cache").join(cached_name()));
    assert_eq!(found(pc.search()), (Origin::Cache, kept.clone()));
    // another of the same build takes its place, and nothing else stays behind
    pc.roots.keep(&id, &file(&BUILD)).expect("it is kept again");
    let left = fs::read_dir(kept.parent().expect("the cache")).expect("it lists").count();
    assert_eq!(left, 1);
}

#[test]
fn a_file_that_cannot_be_kept_says_why() {
    let pc = Pc::new();
    let id = BuildId::of(&BUILD).expect("a build id");
    let in_the_way = pc.write("file", b"");
    let roots = Roots { cache: Some(in_the_way), ..Roots::default() };
    assert!(roots.keep(&id, b"elf").is_err());
    assert!(Roots::default().keep(&id, b"elf").expect_err("no folder").to_string().contains("no cache folder"));
}

/// The places of `system` where the environment is `set`.
fn roots(system: System, set: &[(&str, &Path)]) -> Roots {
    Roots::of(system, |name| set.iter().find(|(key, _)| *key == name).map(|(_, value)| OsString::from(value)))
}

#[test]
fn each_system_has_its_folders() {
    let scratch = tempfile::tempdir().expect("a scratch folder");
    // an absolute path on every system
    let home = scratch.path();
    let xdg = roots(System::Xdg, &[("HOME", home)]);
    assert_eq!(xdg.settings, Some(home.join(".config/ww/config.toml")));
    assert_eq!(xdg.cache, Some(home.join(".cache/ww/elf")));
    let moved = home.join("moved");
    let set = [
        ("HOME", home),
        ("XDG_CACHE_HOME", moved.as_path()),
        ("XDG_CONFIG_HOME", Path::new("relative")),
    ];
    let xdg = roots(System::Xdg, &set);
    assert_eq!(xdg.cache, Some(moved.join("ww/elf")));
    assert_eq!(xdg.settings, Some(home.join(".config/ww/config.toml")), "a relative folder is none");
    let mac = roots(System::Mac, &[("HOME", home)]);
    assert_eq!(mac.settings, Some(home.join("Library/Application Support/ww/config.toml")));
    assert_eq!(mac.cache, Some(home.join("Library/Caches/ww/elf")));
    let windows = roots(System::Windows, &[("USERPROFILE", home), ("APPDATA", home), ("LOCALAPPDATA", moved.as_path())]);
    assert_eq!(windows.settings, Some(home.join("ww/config.toml")));
    assert_eq!(windows.cache, Some(moved.join("ww/elf")));
    assert_eq!(roots(System::Xdg, &[]), Roots::default());
}

#[test]
fn work_runs_on_a_thread_of_its_own() {
    let here = std::thread::current().id();
    let there = block_on(off_thread("work", || std::thread::current().id())).expect("it answers");
    assert_ne!(here, there);
}
