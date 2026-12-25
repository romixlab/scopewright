//! The reader of an import (DATA-6): text comes in from the app, a table goes back.

use std::error::Error;
use std::io;

/// Gives up files, network and more memory than a decoder may take, then reads one import.
///
/// # Errors
///
/// When the process cannot be confined, before it reads anything, or when the connection to the app fails.
pub(crate) fn run() -> Result<(), Box<dyn Error>> {
    sw_process::confine()?.limit_memory(sw_link::MEMORY_MAX)?;
    sw_data::import::serve(&mut io::stdin().lock(), &mut io::stdout().lock())?;
    Ok(())
}
