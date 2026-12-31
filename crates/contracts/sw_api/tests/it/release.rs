//! The numbering of the contracts at a release. Every contract crate keeps its working snapshot in
//! `schema/unreleased.json`, without a version; sessions write it. `just release-files` runs [release_files] with
//! `SW_RELEASE_FILES=1`: a working snapshot that differs from the last numbered one becomes `schema/v{N+1}.json`,
//! and the crate's `VERSION` goes to N+1. Without a difference nothing changes.

use crate::schema::snapshot_text;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The working snapshot of a contract crate, in its directory.
pub const UNRELEASED: &str = "schema/unreleased.json";
/// Set (and not `0`), [release_files] numbers the working snapshots.
const RELEASE_ENV: &str = "SW_RELEASE_FILES";
/// The key that carries the version in a numbered snapshot.
const VERSION_KEY: &str = "version";

/// What a release did to one contract.
#[derive(Debug, PartialEq, Eq)]
enum Numbered {
    /// The working snapshot matches the last numbered one: the version stays.
    Kept(u32),
    /// The working snapshot became this version's.
    Raised(u32),
}

/// The line of the library root that declares the contract's version.
fn version_line(version: u32) -> String {
    format!("pub const VERSION: u32 = {version};")
}

fn numbered_path(dir: &Path, version: u32) -> PathBuf {
    dir.join(format!("schema/v{version}.json"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&read(path)).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The version the crate's `src/lib.rs` declares, and that file's text.
fn version(dir: &Path) -> (u32, String) {
    let path = dir.join("src/lib.rs");
    let text = read(&path);
    let found: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("pub const VERSION: u32 = ")?.strip_suffix(';'))
        .collect();
    let [one] = found.as_slice() else {
        panic!("{}: {} lines `pub const VERSION: u32 = N;`, not one", path.display(), found.len());
    };
    let version = one.parse().unwrap_or_else(|e| panic!("{}: VERSION {one}: {e}", path.display()));
    (version, text)
}

/// The working snapshot with `version` at the place the last numbered snapshot keeps it.
fn with_version(unreleased: &Map<String, Value>, last: &Map<String, Value>, version: u32) -> Value {
    let at = last.keys().position(|key| key == VERSION_KEY).expect("a numbered snapshot has a version");
    let mut out = Map::new();
    for (idx, (key, value)) in unreleased.iter().enumerate() {
        if idx == at {
            out.insert(VERSION_KEY.to_owned(), Value::from(version));
        }
        out.insert(key.clone(), value.clone());
    }
    out.entry(VERSION_KEY).or_insert_with(|| Value::from(version));
    Value::Object(out)
}

/// The crate in `dir` as a release leaves it: its working snapshot numbered when it differs from the last one.
fn number(dir: &Path) -> Numbered {
    let (version, root) = check(dir);
    let Value::Object(unreleased) = read_json(&dir.join(UNRELEASED)) else {
        panic!("{}: not an object", dir.join(UNRELEASED).display());
    };
    let Value::Object(mut last) = read_json(&numbered_path(dir, version)) else {
        panic!("{}: not an object", numbered_path(dir, version).display());
    };
    let order = last.clone();
    last.remove(VERSION_KEY);
    if last == unreleased {
        return Numbered::Kept(version);
    }
    let next = version.checked_add(1).expect("a contract version below u32::MAX");
    let path = numbered_path(dir, next);
    std::fs::write(&path, snapshot_text(&with_version(&unreleased, &order, next))).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let root = root.replacen(&version_line(version), &version_line(next), 1);
    std::fs::write(dir.join("src/lib.rs"), root).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    Numbered::Raised(next)
}

/// The crate in `dir` is numbered as a release left it: `VERSION` names a snapshot, none is numbered past it, and
/// the working snapshot carries no version. Returns `VERSION` and the text of `src/lib.rs`.
fn check(dir: &Path) -> (u32, String) {
    let (version, root) = version(dir);
    let last = numbered_path(dir, version);
    assert!(last.exists(), "{} is missing: VERSION is {version}", last.display());
    let past = numbered_path(dir, version + 1);
    assert!(
        !past.exists(),
        "{} is past VERSION {version}: only `just release-files` numbers a snapshot; remove it and put VERSION back to \
         the last release's",
        past.display()
    );
    let unreleased = read_json(&dir.join(UNRELEASED));
    assert!(
        unreleased.get(VERSION_KEY).is_none(),
        "{} has a version: a working snapshot has none, a release numbers it",
        dir.join(UNRELEASED).display()
    );
    (version, root)
}

/// The directories of the contract crates that keep a schema snapshot.
fn contract_dirs() -> Vec<PathBuf> {
    let contracts = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("sw_api sits in crates/contracts");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(contracts)
        .expect("crates/contracts reads")
        .map(|entry| entry.expect("a directory entry reads").path())
        .filter(|dir| dir.join("schema").is_dir())
        .collect();
    dirs.sort();
    dirs
}

/// What stands before the version in the first line of a script.
const SCRIPT_HEAD: &str = "// scopewright ";

/// The files with scripts that agents and people copy: the guides, the examples and the skill that shows some.
fn script_files() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("sw_api sits in crates/contracts");
    let scripts = crates.join("domain/sw_script");
    let root = crates.parent().expect("crates/ is in the workspace");
    let folders = [
        crates.join("foundation/sw_guide/guide"),
        scripts.join("examples"),
        root.join("examples"),
        root.join("skills/scopewright/references"),
    ];
    let listed = folders.iter().flat_map(|folder| std::fs::read_dir(folder).expect("the folder reads"));
    let mut files: Vec<PathBuf> = listed
        .map(|entry| entry.expect("a directory entry reads").path())
        .filter(|path| path.is_file())
        .collect();
    files.push(scripts.join("src/guide.md"));
    files.sort();
    files
}

/// `text` with `version` in the first line of each script in it.
fn with_script_version(text: &str, version: u32) -> String {
    let mut parts = text.split(SCRIPT_HEAD);
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let rest = part.trim_start_matches(|letter: char| letter.is_ascii_digit());
        out.push_str(SCRIPT_HEAD);
        out.push_str(&version.to_string());
        out.push_str(rest);
    }
    out
}

/// Every script of the guides and the examples is written for this version, so a copied one gives no warning. The
/// release that raises the version writes it into them.
fn scripts_name(version: u32, release: bool) {
    let mut named = 0_usize;
    for path in script_files() {
        let text = read(&path);
        let right = with_script_version(&text, version);
        named += text.matches(SCRIPT_HEAD).count();
        if release && right != text {
            std::fs::write(&path, right).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        } else {
            assert_eq!(text, right, "{}: its scripts are for version {version}", path.display());
        }
    }
    assert!(named >= 20, "only {named} scripts found");
}

/// Every contract is numbered as a release left it; with `SW_RELEASE_FILES=1` (`just release-files`), each working
/// snapshot that changed since the last release gets the next number.
#[test]
fn release_files() {
    let release = std::env::var_os(RELEASE_ENV).is_some_and(|v| !v.is_empty() && v != "0");
    let dirs = contract_dirs();
    assert!(dirs.len() >= 4, "only {} contract crates with a schema", dirs.len());
    for dir in dirs {
        let name = dir.file_name().expect("a crate directory has a name").to_string_lossy().into_owned();
        if release {
            match number(&dir) {
                Numbered::Kept(version) => println!("{name}: VERSION stays {version}"),
                Numbered::Raised(version) => println!("{name}: VERSION {version}, schema/v{version}.json"),
            }
        } else {
            check(&dir);
        }
    }
    let (version, _) = version(Path::new(env!("CARGO_MANIFEST_DIR")));
    scripts_name(version, release);
}

#[test]
fn a_release_writes_its_version_into_each_script() {
    let text = "```rust\n// scopewright 45, reads i2c\n```\n{\"text\":\"// scopewright 9\\nlet\"}";
    let right = "```rust\n// scopewright 46, reads i2c\n```\n{\"text\":\"// scopewright 46\\nlet\"}";
    assert_eq!(with_script_version(text, 46), right);
}

/// A scratch contract crate at `version`, whose last snapshot holds `last` and whose working snapshot `unreleased`.
fn scratch(version: u32, last: &str, unreleased: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a scratch directory");
    std::fs::create_dir_all(dir.path().join("src")).expect("src");
    std::fs::create_dir_all(dir.path().join("schema")).expect("schema");
    let root = format!("//! A contract.\n\n/// Its version.\n{}\n", version_line(version));
    std::fs::write(dir.path().join("src/lib.rs"), root).expect("lib.rs");
    let numbered = serde_json::json!({ "title": "c", "version": version, "items": { "a": last } });
    std::fs::write(numbered_path(dir.path(), version), snapshot_text(&numbered)).expect("the last snapshot");
    let working = serde_json::json!({ "title": "c", "items": { "a": unreleased } });
    std::fs::write(dir.path().join(UNRELEASED), snapshot_text(&working)).expect("the working snapshot");
    dir
}

#[test]
fn a_release_numbers_a_changed_contract_once() {
    let dir = scratch(36, "old", "new");
    assert_eq!(number(dir.path()), Numbered::Raised(37));
    assert_eq!(version(dir.path()).0, 37);
    let expected = serde_json::json!({ "title": "c", "version": 37, "items": { "a": "new" } });
    assert_eq!(read(&numbered_path(dir.path(), 37)), snapshot_text(&expected));
    assert_eq!(number(dir.path()), Numbered::Kept(37), "a second run numbers nothing");
    assert!(!numbered_path(dir.path(), 38).exists());
}

#[test]
fn a_release_without_a_change_keeps_the_version() {
    let dir = scratch(36, "same", "same");
    let before = read(&dir.path().join("src/lib.rs"));
    assert_eq!(number(dir.path()), Numbered::Kept(36));
    assert_eq!(read(&dir.path().join("src/lib.rs")), before);
    assert!(!numbered_path(dir.path(), 37).exists());
}

#[test]
#[should_panic(expected = "only `just release-files` numbers a snapshot")]
fn a_snapshot_numbered_past_version_is_refused() {
    let dir = scratch(36, "old", "new");
    std::fs::write(numbered_path(dir.path(), 37), "{}").expect("a session's own v37");
    check(dir.path());
}
