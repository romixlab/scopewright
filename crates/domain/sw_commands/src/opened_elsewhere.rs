//! The projects the person opened from outside the projects folder, for `session.recent` (FILE-12): one named on the command
//! line, picked in a dialog or dropped on the window. A small file of the app keeps where they lie.
//!
//! The projects folder and the untitled one are listed as they are, so nothing in them is noted here.

use crate::marks;
use core::time::Duration;
use std::io::{Error, ErrorKind, Read as _, Result};
use std::path::{Path, PathBuf};
use sw_paths::{Folders, open_own, take_turn, write_private};
use sw_session_api::RECENT_MAX;

/// Most projects kept; the one opened longest ago goes first.
const KEPT_MAX: usize = RECENT_MAX;

/// Most bytes read of the file: more than [KEPT_MAX] of the longest paths take.
const FILE_BYTES_MAX: u64 = 1024 * 1024;

/// The longest an open waits for another process of the app that writes the file.
const TURN_MAX: Duration = Duration::from_millis(500);

/// Notes that the person opened the project `file`, unless it lies where `folders` are listed anyway.
///
/// # Errors
///
/// What the disk says; the file is as it was then.
pub(crate) fn note(folders: &Folders, file: &Path) -> Result<()> {
    if is_listed_anyway(folders, file) {
        return Ok(());
    }
    let file = std::path::absolute(file)?;
    let list = folders.opened_projects();
    let _turn = take_turn(&list.with_extension("lock"), TURN_MAX)?;
    let mut kept = match read(&list) {
        // what cannot be read is no loss to the next opens
        Err(error) if error.kind() == ErrorKind::InvalidData => {
            marks::project_failed("read as opened before", &error);
            Vec::new()
        }
        read => read?,
    };
    kept.retain(|other| *other != file);
    kept.insert(0, file);
    kept.truncate(KEPT_MAX);
    write_private(&list, &serde_json::to_string_pretty(&kept)?)
}

/// The projects noted, the last opened first; none where the file cannot be read, which is logged.
pub(crate) fn noted(folders: &Folders) -> Vec<PathBuf> {
    read(&folders.opened_projects()).unwrap_or_else(|error| {
        marks::project_failed("read as opened before", &error);
        Vec::new()
    })
}

/// Whether `file` lies right in the projects folder of `folders`, or anywhere in the untitled one.
fn is_listed_anyway(folders: &Folders, file: &Path) -> bool {
    let whole = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let file = whole(file);
    file.parent() == Some(whole(&folders.projects()).as_path()) || file.starts_with(whole(&folders.untitled()))
}

/// The paths `list` holds; none where there is no such file.
fn read(list: &Path) -> Result<Vec<PathBuf>> {
    let Some(file) = open_own(list)? else {
        return Ok(Vec::new());
    };
    let mut text = Vec::new();
    file.take(FILE_BYTES_MAX).read_to_end(&mut text)?;
    let mut kept: Vec<PathBuf> = serde_json::from_slice(&text).map_err(|error| Error::new(ErrorKind::InvalidData, error))?;
    kept.truncate(KEPT_MAX);
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::{KEPT_MAX, note, noted};
    use sw_paths::Folders;

    #[test]
    fn a_project_opened_again_comes_first_and_the_oldest_goes() {
        let root = tempfile::tempdir().expect("a scratch root");
        let folders = Folders::under(root.path().join("data"));
        assert!(noted(&folders).is_empty(), "none opened yet");
        let file = |n: usize| root.path().join(format!("{n}.wwt"));
        for n in 0..=KEPT_MAX {
            note(&folders, &file(n)).expect("noted");
        }
        let kept = noted(&folders);
        assert_eq!((kept.len(), kept.first(), kept.last()), (KEPT_MAX, Some(&file(KEPT_MAX)), Some(&file(1))));
        note(&folders, &file(5)).expect("noted again");
        let kept = noted(&folders);
        assert_eq!((kept.len(), kept.first()), (KEPT_MAX, Some(&file(5))), "moved, not twice");
    }

    #[test]
    fn what_the_folders_list_is_not_noted() {
        let root = tempfile::tempdir().expect("a scratch root");
        let folders = Folders::under(root.path().to_owned());
        for folder in [folders.projects(), folders.untitled()] {
            std::fs::create_dir_all(&folder).expect("the folder");
            let file = folder.join("a.wwt");
            std::fs::write(&file, "a project").expect("a file");
            note(&folders, &file).expect("nothing to do");
        }
        assert!(noted(&folders).is_empty());
    }

    #[test]
    fn a_broken_file_gives_none_and_the_next_open_starts_anew() {
        let root = tempfile::tempdir().expect("a scratch root");
        let folders = Folders::under(root.path().join("data"));
        let file = root.path().join("a.wwt");
        note(&folders, &file).expect("noted");
        std::fs::write(folders.opened_projects(), "[\"cut").expect("broken");
        assert!(noted(&folders).is_empty());
        note(&folders, &file).expect("noted");
        assert_eq!(noted(&folders), [file]);
    }
}
