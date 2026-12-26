//! What this PC keeps, renamed and removed. Neither can be undone: no project holds a history of it.

use crate::error::{io, path};
use crate::pc;
use crate::places::Places;
use std::fs;
use std::path::{Path, PathBuf};
use sw_api_types::DataRoot;
use sw_data_api::{DataError, PathError};

impl Places {
    /// Gives the entry at `from` of this PC the path `to`, under the same root.
    ///
    /// # Errors
    ///
    /// Nothing is renamed then: [PathError::NothingThere], [PathError::WrongRoot] for another root,
    /// [PathError::Malformed] for a name no file may have, [PathError::ReadOnly] for a list of I2C transactions, and
    /// [DiskError::Exists](sw_data_api::DiskError::Exists) where an entry lies at `to`.
    pub fn rename(&self, from: &str, to: &str) -> Result<(), DataError> {
        let library = self.library()?;
        let file = pc::file_to_change(&library, from)?;
        let root = |at| DataRoot::split(at).map(|(root, _)| root);
        if root(from) != root(to) {
            return Err(path(PathError::WrongRoot));
        }
        let place = pc::place_for_kept(&library, to)?;
        pc::folder_for(&place)?;
        self.held().let_go(&file);
        // unlike a rename, a second name is refused where a file lies: another window may have put one there just now
        let renamed = fs::hard_link(&file, &place).and_then(|()| {
            // the old name stays where it cannot go, and then the new one goes again
            fs::remove_file(&file).inspect_err(|_error| drop(fs::remove_file(&place)))
        });
        if let Err(error) = renamed {
            drop_empty(&library, &place);
            return Err(io(&error));
        }
        drop_empty(&library, &file);
        Ok(())
    }

    /// Removes the entries at `paths` of this PC, damaged ones too.
    ///
    /// # Errors
    ///
    /// Nothing is removed then: [PathError::NothingThere], [PathError::Malformed], and [PathError::ReadOnly] for a list of I2C
    /// transactions. Where the disk refuses one, those before it are gone.
    pub fn remove(&self, paths: &[&str]) -> Result<(), DataError> {
        let library = self.library()?;
        let files = paths.iter().map(|at| pc::file_to_change(&library, at)).collect::<Result<Vec<_>, _>>()?;
        for file in files {
            self.held().let_go(&file);
            fs::remove_file(&file).map_err(|error| io(&error))?;
            drop_empty(&library, &file);
        }
        Ok(())
    }

    /// The folder of this PC's entries by its path without a link.
    fn library(&self) -> Result<PathBuf, DataError> {
        self.folder().canonicalize().map_err(|error| io(&error))
    }
}

/// Removes the folders above `file` that hold nothing any more, up to those that `library` begins with: a folder left behind
/// would show nowhere and still take its name.
fn drop_empty(library: &Path, file: &Path) {
    let above = file
        .ancestors()
        .skip(1)
        .take_while(|folder| folder.parent().is_some_and(|parent| parent != library && parent.starts_with(library)));
    for folder in above {
        // one that holds something is refused, and so are those above it
        if fs::remove_dir(folder).is_err() {
            break;
        }
    }
}
