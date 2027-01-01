//! Spilled untitled projects left in the untitled folder by an earlier quit or crash, offered back at the next start
//! (PLAT-20).
//!
//! At start [scan] removes those without tapes or user items and those left for `session.untitled_keep_days` or
//! more, each logged, and gives the rest. `session.untitled` lists them, `session.open` opens one as any other
//! project file, `session.discard_untitled` removes one unopened.
#![cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the browser keeps no project files (PLAT-6)"))]

#[cfg(not(target_arch = "wasm32"))]
use crate::limits;
#[cfg(not(target_arch = "wasm32"))]
use crate::marks;
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;
use std::time::SystemTime;
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::{Captures, Tick};
#[cfg(not(target_arch = "wasm32"))]
use sw_paths::Folders;
#[cfg(not(target_arch = "wasm32"))]
use sw_session::Tapes;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_clock::SessionClock;
use sw_settings::Bytes;
use ww_si::Secs;

/// A spilled untitled project left in the untitled folder, offered back at start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Recoverable {
    pub(crate) path: PathBuf,
    pub(crate) bytes: Bytes,
    pub(crate) age: Secs<u64>,
}

/// Removes the scratch projects of `folders`' untitled folder without tapes or user items, and those left for `keep`
/// or more, each logged; gives the rest, by their path. A scratch project is a project file with its folder of files,
/// or a folder of pieces spilled by 0.28 and earlier; a folder of files without its project file is removed.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn scan(folders: &Folders, keep: Secs<u64>) -> Vec<Recoverable> {
    let Ok(entries) = std::fs::read_dir(folders.untitled()) else {
        return Vec::new();
    };
    let paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    let mut found: Vec<Recoverable> = paths
        .iter()
        .filter(|path| !path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.')))
        .filter_map(|path| {
            if sw_project_file::is_files_dir(path) {
                orphan(path, &paths)
            } else {
                scanned(path, keep)
            }
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// Removes the folder of files `files` when no project of `paths` owns it; never offered back.
#[cfg(not(target_arch = "wasm32"))]
fn orphan(files: &Path, paths: &[PathBuf]) -> Option<Recoverable> {
    let owned = paths.iter().any(|path| path.as_path() != files && sw_project_file::files_dir(path) == files);
    if owned {
        return None;
    }
    match std::fs::remove_dir_all(files) {
        Ok(()) => {
            if let Some(path) = files.to_str() {
                marks::untitled_removed("without its project", path);
            }
        }
        Err(error) => marks::project_failed("removed", &error),
    }
    None
}

/// The scratch project at `path` as a [Recoverable], or `None` once it is removed: past `keep`, or without tapes or
/// user items, or not a project any more. One another process writes stays and is not offered.
#[cfg(not(target_arch = "wasm32"))]
fn scanned(path: &Path, keep: Secs<u64>) -> Option<Recoverable> {
    let age = age_of(path);
    if age >= keep {
        return removed("left past session.untitled_keep_days", path);
    }
    match holds_something(path) {
        Ok(false) => removed("without tapes or user items", path),
        Ok(true) => Some(Recoverable {
            path: path.to_path_buf(),
            bytes: Bytes::new(sw_project_file::bytes(path)),
            age,
        }),
        Err(Unopened::Held) => None,
        Err(Unopened::NoProject) => removed("not a project", path),
    }
}

/// Removes the project at `path` with its folder of files, logs `why`, and gives `None`: it is not offered back.
#[cfg(not(target_arch = "wasm32"))]
fn removed(why: &'static str, path: &Path) -> Option<Recoverable> {
    if let Err(error) = sw_project_file::remove(path) {
        marks::project_failed("removed", &error);
        return None;
    }
    if let Some(path) = path.to_str() {
        marks::untitled_removed(why, path);
    }
    None
}

/// Why a file of the untitled folder does not open.
#[cfg(not(target_arch = "wasm32"))]
enum Unopened {
    /// Another process writes it: the untitled session of an app that runs beside this one.
    Held,
    /// It holds no project.
    NoProject,
}

/// Whether the scratch project at `path` holds something ([Tapes::holds_something]). It is opened to write, which finds one another
/// process holds and mends one a crash left, and closed again with the modified times it had, which [age_of] reads.
#[cfg(not(target_arch = "wasm32"))]
fn holds_something(path: &Path) -> Result<bool, Unopened> {
    let before = written(path);
    let clock = SessionClock::new([0; 16], Tick(0));
    let captures = Captures::open(path, limits::app_session([0; 16]), clock)
        .map_err(|error| if error.locked() { Unopened::Held } else { Unopened::NoProject })?;
    let tapes = Tapes::stored(captures.clone(), [0; 16]);
    crate::quitting::close(&captures);
    if let Some(before) = before
        && let Err(error) = written_at_most(path, before)
    {
        marks::project_failed("dated", &error);
    }
    let tapes = tapes.map_err(|_error| Unopened::NoProject)?;
    Ok(tapes.holds_something())
}

/// Sets the modified time of each file under `path` written after `when` to `when`.
#[cfg(not(target_arch = "wasm32"))]
fn written_at_most(path: &Path, when: SystemTime) -> std::io::Result<()> {
    if !path.is_dir() {
        return file_written_at_most(path, when);
    }
    for entry in std::fs::read_dir(path)? {
        written_at_most(&entry?.path(), when)?;
    }
    Ok(())
}

/// Sets the modified time of the file at `path` to `when`, if it is later.
#[cfg(not(target_arch = "wasm32"))]
fn file_written_at_most(path: &Path, when: SystemTime) -> std::io::Result<()> {
    if std::fs::metadata(path)?.modified()? <= when {
        return Ok(());
    }
    std::fs::File::options().append(true).open(path)?.set_modified(when)
}

/// How long ago the project at `path` was last written; now for one with no file.
#[cfg(not(target_arch = "wasm32"))]
fn age_of(path: &Path) -> Secs<u64> {
    let newest = written(path).unwrap_or_else(SystemTime::now);
    let elapsed = SystemTime::now().duration_since(newest).unwrap_or(Duration::ZERO);
    Secs::new(elapsed.as_secs())
}

/// When the project at `path` was last written: the latest modified time of its file, or of a file under its folder
/// of pieces, and of a file under its folder of files; `None` with no file.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn written(path: &Path) -> Option<SystemTime> {
    newest_mtime(path).max(newest_mtime(&sw_project_file::files_dir(path)))
}

/// The latest modified time of a file under `path`, recursively; `None` for a folder with none, or that cannot be
/// read.
fn newest_mtime(path: &Path) -> Option<SystemTime> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_dir() {
        return meta.modified().ok();
    }
    let entries = std::fs::read_dir(path).ok()?;
    entries.flatten().filter_map(|entry| newest_mtime(&entry.path())).max()
}

#[cfg(test)]
mod tests {
    use super::scan;
    use crate::limits;
    use std::fs::File;
    use std::time::{Duration, SystemTime};
    use sw_capture::{Captures, Tick};
    use sw_paths::Folders;
    use sw_session_clock::SessionClock;
    use ww_si::Secs;

    #[test]
    fn a_project_another_process_writes_stays_and_is_not_offered() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let folders = Folders::under(root.path().to_owned());
        std::fs::create_dir_all(folders.untitled()).expect("the untitled folder");
        let file = folders.untitled().join("held.wwt");
        let clock = SessionClock::new([1; 16], Tick(0));
        let writer = Captures::open(&file, limits::app_session([1; 16]), clock).expect("a project held open");
        assert!(scan(&folders, KEEP).is_empty(), "not offered while its app runs");
        assert!(file.exists(), "the writer's data stays");
        drop(writer);
    }

    /// The keep duration every test here scans with: 14 days.
    const KEEP: Secs<u64> = Secs::new(1_209_600);

    /// A folder has no eventfull piece files, so it reads as having no tapes.
    #[test]
    fn an_empty_scratch_folder_is_removed() {
        let root = tempfile::tempdir().expect("a scratch root");
        let folders = Folders::under(root.path().to_owned());
        let folder = folders.untitled().join("empty");
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let found = scan(&folders, KEEP);
        assert!(found.is_empty(), "an empty scratch folder is not offered back");
        assert!(!folder.exists(), "an empty scratch folder is removed");
    }

    /// A folder left for the keep duration is removed, whatever it holds.
    #[test]
    fn a_folder_left_past_keep_is_removed() {
        let root = tempfile::tempdir().expect("a scratch root");
        let folders = Folders::under(root.path().to_owned());
        let folder = folders.untitled().join("old");
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let file = folder.join("something");
        File::create(&file)
            .expect("a file in it")
            .set_modified(SystemTime::now() - Duration::from_secs(2_419_200))
            .expect("the mtime moves");
        let found = scan(&folders, KEEP);
        assert!(found.is_empty(), "an old scratch folder is not offered back");
        assert!(!folder.exists(), "an old scratch folder is removed");
    }

    /// A folder that is not an eventfull project at all is removed too: it cannot be recovered either way.
    #[test]
    fn a_folder_that_does_not_open_as_a_project_is_removed() {
        let root = tempfile::tempdir().expect("a scratch root");
        let folders = Folders::under(root.path().to_owned());
        let folder = folders.untitled().join("junk");
        std::fs::create_dir_all(&folder).expect("the folder is made");
        File::create(folder.join("not-a-project")).expect("a file that is not a project");
        let found = scan(&folders, KEEP);
        assert!(found.is_empty());
        assert!(!folder.exists());
    }

    /// No untitled folder yet: nothing to scan, nothing to remove.
    #[test]
    fn no_untitled_folder_scans_as_empty() {
        let root = tempfile::tempdir().expect("a scratch root");
        let folders = Folders::under(root.path().to_owned());
        assert!(scan(&folders, KEEP).is_empty());
    }
}
