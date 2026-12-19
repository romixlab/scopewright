//! Spilled untitled projects left in the untitled folder by an earlier quit or crash, offered back at the next start
//! (PLAT-20).
//!
//! At start [scan] removes those without tapes or user items and those left for `session.untitled_keep_days` or
//! more, each logged, and gives the rest. `session.untitled` lists them, `session.open` opens one as any other
//! project file, `session.discard_untitled` removes one unopened.
#![cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the browser keeps no project files (PLAT-6)"))]

#[cfg(not(target_arch = "wasm32"))]
use crate::marks;
#[cfg(not(target_arch = "wasm32"))]
use crate::memory;
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;
use std::time::SystemTime;
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::{Captures, SessionClock, Tick};
#[cfg(not(target_arch = "wasm32"))]
use sw_paths::Folders;
#[cfg(not(target_arch = "wasm32"))]
use sw_session::Tapes;
use sw_settings::Bytes;
use ww_si::Secs;

/// A spilled untitled project left in the untitled folder, offered back at start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Recoverable {
    pub(crate) path: PathBuf,
    pub(crate) bytes: Bytes,
    pub(crate) age: Secs<u64>,
}

/// Removes the scratch folders of `folders`' untitled folder without tapes or user items, and those left for `keep`
/// or more, each logged; gives the rest, by their path.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn scan(folders: &Folders, keep: Secs<u64>) -> Vec<Recoverable> {
    let Ok(entries) = std::fs::read_dir(folders.untitled()) else {
        return Vec::new();
    };
    let mut found: Vec<Recoverable> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| scanned(&entry.path(), keep))
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// The scratch `folder` as a [Recoverable], or `None` once it is removed: past `keep`, or without tapes or user
/// items, or not a project any more.
#[cfg(not(target_arch = "wasm32"))]
fn scanned(folder: &Path, keep: Secs<u64>) -> Option<Recoverable> {
    let age = age_of(folder);
    if age >= keep {
        return removed("left past session.untitled_keep_days", folder);
    }
    match opened(folder) {
        Ok(tapes) if tapes.list().is_empty() && !tapes.has_items() => removed("without tapes or user items", folder),
        Ok(_) => Some(Recoverable {
            path: folder.to_path_buf(),
            bytes: Bytes::new(memory::disk_bytes(folder)),
            age,
        }),
        Err(()) => removed("not a project", folder),
    }
}

/// Removes `folder`, logs `why`, and gives `None`: the folder is not offered back.
#[cfg(not(target_arch = "wasm32"))]
fn removed(why: &'static str, folder: &Path) -> Option<Recoverable> {
    if let Err(error) = std::fs::remove_dir_all(folder) {
        marks::project_failed("removed", &error);
        return None;
    }
    if let Some(path) = folder.to_str() {
        marks::untitled_removed(why, path);
    }
    None
}

/// The project at the scratch `folder`, its tapes as stored there.
#[cfg(not(target_arch = "wasm32"))]
fn opened(folder: &Path) -> Result<Tapes, ()> {
    let clock = SessionClock::new([0; 16], Tick(0));
    let captures = Captures::open(folder, memory::app_session([0; 16]), clock).map_err(|_| ())?;
    Tapes::stored(captures, [0; 16]).map_err(|_| ())
}

/// How long ago `folder`'s newest file was written; the folder's own time once it holds none.
#[cfg(not(target_arch = "wasm32"))]
fn age_of(folder: &Path) -> Secs<u64> {
    let newest = newest_mtime(folder).unwrap_or_else(SystemTime::now);
    let elapsed = SystemTime::now().duration_since(newest).unwrap_or(Duration::ZERO);
    Secs::new(elapsed.as_secs())
}

/// The latest modified time of a file under `path`, recursively; `None` for a folder with none, or that cannot be
/// read.
pub(crate) fn newest_mtime(path: &Path) -> Option<SystemTime> {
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
    use std::fs::File;
    use std::time::{Duration, SystemTime};
    use sw_paths::Folders;
    use ww_si::Secs;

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
