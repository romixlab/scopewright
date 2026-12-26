//! A file that a command writes and that was not there before.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;

/// Writes `bytes` to the new file `file`, in a new folder where there is none; a file that is there stays as it is.
///
/// # Errors
///
/// When a file is there already, or the disk takes none.
pub fn write(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut new = OpenOptions::new().write(true).create_new(true).open(file)?;
    new.write_all(bytes)?;
    new.sync_all()
}
