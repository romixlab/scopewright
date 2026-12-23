//! Where a program lies on this PC.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// A program that is in none of the folders searched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFound {
    /// Its name: "claude".
    pub program: String,
    /// The folders searched, in order.
    pub searched: Vec<PathBuf>,
}

impl core::fmt::Display for NotFound {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} is in none of the {} folders searched", self.program, self.searched.len())
    }
}

impl core::error::Error for NotFound {}

/// The file that runs `program`: `given` when the person named one, else the first in the folders of `path`, the value
/// of `PATH` in the environment the program will get, then in the folders the installers use.
///
/// # Errors
///
/// [NotFound] with the folders searched.
pub fn find(program: &str, path: Option<&OsStr>, given: Option<&Path>) -> Result<PathBuf, NotFound> {
    if let Some(given) = given.filter(|given| given.is_file()) {
        return Ok(given.to_owned());
    }
    // TODO(AI-26): the folders the installers use (`~/.local/bin`, `~/.claude/local`, Homebrew, npm's), after PATH.
    let folders: Vec<PathBuf> = path.map(|path| std::env::split_paths(path).collect()).unwrap_or_default();
    find_in(program, folders)
}

/// The first file of `folders` that runs `program`.
///
/// # Errors
///
/// [NotFound] with `folders`.
pub fn find_in(program: &str, folders: Vec<PathBuf>) -> Result<PathBuf, NotFound> {
    // TODO(AI-26): whether the file may be run (its mode on Unix, the endings of PATHEXT on Windows).
    let found = folders.iter().map(|folder| folder.join(program)).find(|file| file.is_file());
    found.ok_or_else(|| NotFound { program: program.to_owned(), searched: folders })
}
