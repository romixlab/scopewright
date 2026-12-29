//! The files of a folder the person gave, for an import of many files (DATA-15).

use crate::picked::From;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use ww_si::Count;
use ww_si::units::Item;

/// The most entries of all folders of one import that are looked at.
pub const FOLDER_ENTRIES_MAX: Count<Item, u32> = Count::new(10_000);

/// What lies in the folders of one import, as it is found.
#[derive(Debug, Default)]
pub(crate) struct Walk {
    /// How many entries were seen.
    entries: Count<Item, u32>,
    /// The names of what lies in them that is no plain file: the folders below, a pipe.
    pub(crate) others: Vec<String>,
    /// The names of the folders with entries that nobody looked at, as [FOLDER_ENTRIES_MAX] was reached.
    pub(crate) cut: Vec<String>,
}

/// The last part of `path`, for a person.
pub(crate) fn name_of(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

impl Walk {
    /// The plain files right in `folder`, by name; none of a folder below it.
    pub(crate) fn files(&mut self, folder: &Path) -> io::Result<Vec<From>> {
        let mut files: Vec<PathBuf> = Vec::new();
        for entry in fs::read_dir(folder)? {
            if self.entries >= FOLDER_ENTRIES_MAX {
                self.cut.push(name_of(folder));
                break;
            }
            self.entries = self.entries.saturating_add(Count::new(1));
            let path = entry?.path();
            // a link counts as what it leads to
            if fs::metadata(&path).is_ok_and(|meta| meta.is_file()) {
                files.push(path);
            } else {
                self.others.push(name_of(&path));
            }
        }
        files.sort();
        self.others.sort();
        Ok(files.into_iter().map(From::Disk).collect())
    }
}
