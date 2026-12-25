//! The reader of an import (DATA-6): text comes in from the app, a table goes back.

use std::error::Error;

/// Gives up files, network and more memory than a decoder may take, then reads one import.
///
/// # Errors
///
/// When the process cannot be confined; else always, as no reader is built yet.
pub(crate) fn run() -> Result<(), Box<dyn Error>> {
    sw_process::confine()?.limit_memory(sw_link::MEMORY_MAX)?;
    // TODO(DATA-6): read the text the app sends with sw_import_csv.
    Err("this version of the worker reads no imports".into())
}
