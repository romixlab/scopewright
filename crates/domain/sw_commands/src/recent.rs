//! The projects to open again (PLAT-8): `session.recent` lists those saved in the projects folder together with the
//! spilled untitled ones left by an earlier quit or crash (PLAT-20), newest first, each marked which it is. The person also
//! gets those they opened from elsewhere ([crate::opened_elsewhere]); an agent or a script is not told where these lie.
//! `session.open_projects_folder` shows the projects folder in the system's file manager.
#![cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the browser keeps no project files (PLAT-6)"))]

use crate::marks;
use crate::project::EXTENSION;
use crate::recovery::Recoverable;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use sw_capture::project_file;
use sw_paths::Folders;
use sw_session_api::{PROJECT_PATH_MAX, ProjectPathOwned, RECENT_MAX, RecentKind, RecentProjectOwned};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Secs};

/// The recent projects of `folders`, those `opened` from elsewhere that are still there and the untitled ones in `untitled`,
/// newest first, at most [RECENT_MAX].
pub(crate) fn list(folders: &Folders, opened: &[PathBuf], untitled: &[Recoverable]) -> Vec<RecentProjectOwned> {
    let now = SystemTime::now();
    let elsewhere = opened
        .iter()
        .filter_map(|path| Some((path.clone(), project_file::bytes(path), crate::recovery::written(path)?)));
    let saved = saved(&folders.projects())
        .into_iter()
        .chain(elsewhere)
        .map(|(path, bytes, written)| (path, RecentKind::Saved, bytes, written));
    let left = untitled.iter().map(|found| {
        let written = now.checked_sub(std::time::Duration::from_secs(found.age.get())).unwrap_or(SystemTime::UNIX_EPOCH);
        (found.path.clone(), RecentKind::Untitled, found.bytes.get(), written)
    });
    let mut all: Vec<_> = saved.chain(left).collect();
    all.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.cmp(&b.0)));
    all.into_iter()
        .filter_map(|(path, kind, bytes, written)| {
            let text = MaxLen::<String, PROJECT_PATH_MAX>::new(path.to_str()?.to_owned()).ok()?;
            let age = now
                .duration_since(written)
                .map_or(0, |elapsed| u32::try_from(elapsed.as_secs()).unwrap_or(u32::MAX));
            Some(RecentProjectOwned {
                path: ProjectPathOwned(text),
                kind,
                bytes: Count::new(bytes),
                age: Secs::new(age),
            })
        })
        .take(RECENT_MAX)
        .collect()
}

/// The projects in `folder`, each a `.wwt` file (or a folder of pieces saved by 0.28 and earlier): path, bytes with its folder
/// of files, and when last written; none for a folder that cannot be read.
fn saved(folder: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == EXTENSION))
        .filter_map(|entry| {
            let path = entry.path();
            let written = crate::recovery::written(&path).or_else(|| entry.metadata().ok()?.modified().ok())?;
            Some((path.clone(), project_file::bytes(&path), written))
        })
        .collect()
}

/// Shows `folder` in the system's file manager, making it first when it is not there yet. The manager runs on its
/// own; a thread waits for it to end.
///
/// # Errors
///
/// When the folder cannot be made or the manager does not start.
pub fn show(folder: &Path) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(folder)?;
    open(folder)
}

/// Opens the file or folder at `path` in the program the system has for it, which runs on its own; a thread waits for it to
/// end.
pub fn open(path: &Path) -> Result<(), std::io::Error> {
    let mut program = std::process::Command::new(opener()).arg(path).spawn()?;
    std::thread::spawn(move || {
        if let Err(error) = program.wait() {
            marks::project_failed("shown", &error);
        }
    });
    Ok(())
}

/// The program that opens files and folders on this system.
const fn opener() -> &'static str {
    if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    }
}

#[cfg(test)]
mod tests {
    use super::list;
    use crate::recovery::Recoverable;
    use std::fs::File;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};
    use sw_paths::Folders;
    use sw_session_api::RecentKind;
    use sw_settings::Bytes;
    use ww_si::Secs;

    #[test]
    fn saved_and_untitled_are_listed_newest_first_each_marked() {
        let root = tempfile::tempdir().expect("a scratch root");
        let folders = Folders::under(root.path().to_owned());
        std::fs::create_dir_all(folders.projects()).expect("the folder");
        let old = folders.projects().join("old.wwt");
        let new = folders.projects().join("new.wwt");
        for (file, days) in [(&old, 10), (&new, 1)] {
            File::create(file)
                .expect("a project")
                .set_modified(SystemTime::now() - Duration::from_secs(days * 86_400))
                .expect("mtime");
        }
        File::create(folders.projects().join("notes.txt")).expect("not a project");
        let spill = Recoverable {
            path: PathBuf::from("/untitled/a-0"),
            bytes: Bytes::new(5),
            age: Secs::new(5 * 86_400),
        };
        let elsewhere = root.path().join("given.wwt");
        File::create(&elsewhere)
            .expect("a project")
            .set_modified(SystemTime::now() - Duration::from_secs(3 * 86_400))
            .expect("mtime");
        let listed = list(&folders, &[elsewhere, root.path().join("gone.wwt")], &[spill]);
        let seen: Vec<_> = listed
            .iter()
            .map(|found| (found.path.0.as_str().rsplit('/').next().unwrap_or("").to_owned(), found.kind))
            .collect();
        assert_eq!(
            seen,
            [
                ("new.wwt".to_owned(), RecentKind::Saved),
                ("given.wwt".to_owned(), RecentKind::Saved),
                ("a-0".to_owned(), RecentKind::Untitled),
                ("old.wwt".to_owned(), RecentKind::Saved),
            ],
            "newest first, a text file and a project that is gone left out"
        );
    }

    #[test]
    fn no_projects_folder_lists_nothing() {
        let root = tempfile::tempdir().expect("a scratch root");
        assert!(list(&Folders::under(root.path().to_owned()), &[], &[]).is_empty(), "nothing saved, nothing left");
    }
}
