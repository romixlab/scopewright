//! Where the files of data taken out go (DATA-2).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_capture::eventfull_store::Store;
use sw_data::disk::Taking;
use sw_data_api::{DataError, DiskError};

fn disk(why: DiskError) -> DataError {
    DataError::Disk { why }
}

/// Where the files of a call go.
#[derive(Debug)]
pub(crate) struct Goes {
    /// The file or the folder it names.
    pub(crate) to: PathBuf,
    /// The file of each entry within that folder.
    pub(crate) within: Vec<PathBuf>,
    /// Those of all these that agents follow as instructions, as the gate showed them; none for a person.
    pub(crate) instructions: Vec<String>,
}

impl Goes {
    /// The place of each of `entries`.
    pub(crate) fn places(self, entries: &[&str]) -> Result<Vec<PathBuf>, DataError> {
        let is_folder = entries.len() > 1 || self.to.is_dir();
        if is_folder && self.to.is_file() {
            return Err(disk(DiskError::Exists));
        }
        let named = sw_data::disk::places(entries, &self.to, is_folder)?;
        Ok(if is_folder { self.within } else { named })
    }
}

/// The files at `entries` of `from`, for their `places` with what lies there now. Never over a project: one that comes there
/// later stays too, as nothing is written over that was not there now.
pub(crate) fn taking(from: &Arc<Store>, (entries, places): (&[&str], Vec<PathBuf>), replace: bool) -> Result<Taking, DataError> {
    let taking = Taking::new(from, entries, places, replace)?;
    let is_project = |file: &Path| {
        file.extension()
            .is_some_and(|found| found.eq_ignore_ascii_case(sw_session_host::calls::PROJECT_EXTENSION))
    };
    if taking.goes_over(is_project) {
        return Err(disk(DiskError::Refused));
    }
    Ok(taking)
}
