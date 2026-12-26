//! The files a description names.

use std::path::PathBuf;
use sw_chart_tracks::read_text;
use ve_chart_doc::limits::FILE_BYTES_MAX;
use ve_chart_doc::{FileError, Sources};

/// The files a description names, each at the path that its caller's function gives for the name, or refused by it.
#[derive(Debug, Clone, Copy)]
pub struct Files<F>(pub F);

impl<F: Fn(&str) -> Result<PathBuf, FileError>> Sources for Files<F> {
    fn text(&self, name: &str) -> Result<String, FileError> {
        let path = (self.0)(name)?;
        read_text(&path, FILE_BYTES_MAX).map_err(|error| FileError(error.to_string()))
    }
}
