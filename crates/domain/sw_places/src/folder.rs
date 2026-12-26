//! The files of a folder, and a file of it by its path.

use crate::error::{io, path};
use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use sw_data::names;
use sw_data_api::{DataError, PathError};

/// Most files and folders of a place that are looked at.
const LOOKED_AT_MAX: usize = 20_000;
/// Most folders in each other.
const DEPTH_MAX: usize = 32;

/// A file of a folder.
pub(crate) struct Entry {
    /// Its path from the folder on, its parts with `/` between.
    pub(crate) name: String,
    pub(crate) file: PathBuf,
    pub(crate) said: Metadata,
}

/// The files of `root` and of the folders in it; none where it is not there. Links are not followed. Left out are those
/// whose name begins with a dot, or that no entry may have.
///
/// # Errors
///
/// [PathError::TooMany] for a folder with more than [LOOKED_AT_MAX] in it, and what the disk says of `root`.
pub(crate) fn files(root: &Path) -> Result<Vec<Entry>, DataError> {
    let mut found = Vec::new();
    let mut looked_at = 0_usize;
    let mut folders = vec![(String::new(), root.to_owned(), 0_usize)];
    while let Some((above, folder, depth)) = folders.pop() {
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            // one inside that this person may not open hides nothing else
            Err(error) if depth > 0 || error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(io(&error)),
        };
        for entry in entries.flatten() {
            looked_at += 1;
            if looked_at > LOOKED_AT_MAX {
                return Err(path(PathError::TooMany));
            }
            let Some(name) = entry.file_name().to_str().filter(|name| is_shown(name)).map(|name| format!("{above}{name}")) else {
                continue;
            };
            // of the entry itself, not of what a link leads to
            let Ok(said) = entry.metadata() else { continue };
            if said.is_dir() && depth < DEPTH_MAX {
                folders.push((format!("{name}/"), entry.path(), depth + 1));
            } else if said.is_file() {
                found.push(Entry { name, file: entry.path(), said });
            }
        }
    }
    Ok(found)
}

fn is_shown(name: &str) -> bool {
    !name.starts_with('.') && names::check(name).is_ok()
}

/// The file `name` of `root`, its parts with `/` between, where it lies with all links on the way followed.
///
/// # Errors
///
/// [PathError::NothingThere] for a name that [files] does not show, where nothing is, and for one that a link leads out of
/// `root`.
pub(crate) fn file_in(root: &Path, name: &str) -> Result<PathBuf, DataError> {
    let nothing = path(PathError::NothingThere);
    if !name.split('/').all(is_shown) {
        return Err(nothing);
    }
    let root = root.canonicalize().map_err(|error| io(&error))?;
    let named = root.join(name);
    let file = named.canonicalize().map_err(|error| io(&error))?;
    if file != named { Err(nothing) } else { Ok(file) }
}
