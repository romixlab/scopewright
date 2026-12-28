//! Where the benches keep their files: an agent writes under no hidden folder, so no part of that path begins with a dot,
//! wherever the tests run.

use std::path::{Component, Path, PathBuf};
use tempfile::TempDir;

/// A scratch folder whose path has no hidden part.
pub(crate) fn visible() -> TempDir {
    let folders = [
        std::env::temp_dir(),
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
        PathBuf::from("/tmp"),
    ];
    visible_in(&folders)
}

/// A scratch folder in the first of `folders` that is there and has no hidden part.
fn visible_in(folders: &[PathBuf]) -> TempDir {
    let folder = folders.iter().find(|folder| is_visible(folder));
    let folder = folder.unwrap_or_else(|| panic!("each of {folders:?} is missing or has a part that begins with a dot"));
    // the name it gives by itself begins with a dot
    tempfile::Builder::new().prefix("bench").tempdir_in(folder).expect("a scratch folder")
}

/// Whether `folder` is there and no part of its path begins with a dot, its links followed as the app follows them.
fn is_visible(folder: &Path) -> bool {
    let is_hidden = |part: Component<'_>| matches!(part, Component::Normal(name) if name.as_encoded_bytes().starts_with(b"."));
    folder.canonicalize().is_ok_and(|folder| !folder.components().any(is_hidden))
}

#[test]
fn a_bench_lies_under_no_hidden_folder() {
    let outer = visible();
    let [hidden, seen] = [".hidden/tmp", "seen"].map(|name| outer.path().join(name));
    for folder in [&hidden, &seen] {
        std::fs::create_dir_all(folder).expect("a folder");
    }
    let chosen = visible_in(&[outer.path().join("missing"), hidden, seen.clone()]);
    assert_eq!(chosen.path().parent(), Some(seen.as_path()), "the first that is there and has no hidden part");
    assert!(is_visible(chosen.path()), "nor has its own name one");
}
