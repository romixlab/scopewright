//! A project on disk: its project file `<name>.wwt` and, beside it, the folder `<name>.files/` of its stream files
//! and saved runs. A project saved by 0.28 and earlier is a folder `<name>.wwt/` of piece files instead; it opens as the
//! project, and [Captures::join_into] makes it one file.

use crate::{CaptureError, Captures};
use std::io;
use std::path::{Path, PathBuf};

/// The folder beside project file `project` for its other files: `<name>.files`.
pub fn files_dir(project: &Path) -> PathBuf {
    eventfull_store::layout::files_dir(project)
}

/// Whether `path` names a folder of files of a project ([files_dir]) by its extension.
pub fn is_files_dir(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "files")
}

/// Whether neither project file `project` nor its folder of files is there: a project can be made at `project`.
///
/// # Errors
///
/// The I/O error that kept either from being looked up.
pub fn is_free(project: &Path) -> io::Result<bool> {
    Ok(!project.try_exists()? && !files_dir(project).try_exists()?)
}

/// Whether `project` is a project kept as a folder of piece files, saved by 0.28 and earlier.
pub fn is_folder(project: &Path) -> bool {
    project.is_dir()
}

/// Removes the project at `project`: its file, or its folder of pieces, and its folder of files. What is not there
/// is removed already.
///
/// # Errors
///
/// The I/O error of the file's or the folder's removal, the file's when both fail; both are tried.
pub fn remove(project: &Path) -> io::Result<()> {
    let own = if is_folder(project) {
        std::fs::remove_dir_all(project)
    } else {
        std::fs::remove_file(project)
    };
    let files = std::fs::remove_dir_all(files_dir(project));
    gone(own).and(gone(files))
}

/// Moves the project at `from` to `to`: its file and its folder of files, the file first. `to` must be free
/// ([is_free]).
///
/// # Errors
///
/// The I/O error of a rename: one of the folder of files moves the file back.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(from, to)?;
    let files = files_dir(from);
    if !files.try_exists()? {
        return Ok(());
    }
    std::fs::rename(&files, files_dir(to)).inspect_err(|_| {
        // the file goes back to the folder of files it came with
        _ = std::fs::rename(to, from);
    })
}

/// The bytes the project at `project` takes on disk: its file, or every file under its folder of pieces, and every
/// file under its folder of files.
pub fn bytes(project: &Path) -> u64 {
    bytes_under(project).saturating_add(bytes_under(&files_dir(project)))
}

/// The bytes of the file at `path`, or of every file under the folder at `path`; 0 for what is not there.
fn bytes_under(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
    if !meta.is_dir() {
        return meta.len();
    }
    let Ok(entries) = std::fs::read_dir(path) else { return 0 };
    entries.flatten().map(|entry| bytes_under(&entry.path())).fold(0, u64::saturating_add)
}

/// `result`, a removal of what is not there counted as done.
pub fn gone(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

impl Captures {
    /// Closes this store of a project kept as a folder of pieces ([is_folder]) and joins the folder into the new
    /// project file `to`, which reads every run as the folder did. The folder stays as it was; the project opens from
    /// `to` ([Self::open]). A `to` beside the folder under the same name, once the folder is gone, keeps its folder of
    /// files.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] for a store not of a folder, one open to read, or with a run of its own still open: the
    /// store stays open. A join that fails closes the store and leaves nothing at `to`.
    pub fn join_into(&self, to: &Path) -> Result<(), CaptureError> {
        Ok(self.store().join_into(to)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_its_file_and_its_folder_of_files() {
        let root = tempfile::tempdir().expect("scratch");
        let project = root.path().join("bench.wwt");
        assert!(is_free(&project).expect("looked up"), "nothing there");
        assert!(is_files_dir(&files_dir(&project)), "its folder of files is one by name");
        std::fs::create_dir(files_dir(&project)).expect("folder of files");
        assert!(!is_free(&project).expect("looked up"), "its folder of files alone takes the name");
        std::fs::write(&project, [0; 10]).expect("file");
        std::fs::write(files_dir(&project).join("run.wwt"), [0; 5]).expect("stream file");
        assert_eq!(bytes(&project), 15, "the file and its folder");

        let to = root.path().join("renamed.wwt");
        rename(&project, &to).expect("renamed");
        assert!(is_free(&project).expect("looked up"), "both moved");
        assert_eq!(bytes(&to), 15, "with what they hold");
        remove(&to).expect("removed");
        assert!(is_free(&to).expect("looked up"), "both gone");
        remove(&to).expect("what is gone is removed already");
    }

    #[test]
    fn a_folder_project_is_removed_whole() {
        let root = tempfile::tempdir().expect("scratch");
        let project = root.path().join("old.wwt");
        std::fs::create_dir(&project).expect("folder of pieces");
        std::fs::write(project.join("00000000.wwt"), [0; 7]).expect("piece");
        assert!(is_folder(&project), "a folder project");
        assert_eq!(bytes(&project), 7, "its pieces");
        remove(&project).expect("removed");
        assert!(!project.exists(), "gone");
    }
}
