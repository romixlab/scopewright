//! The reader of an import (DATA-6, DATA-15): text comes in from the app, or the bytes of any file that a reader asks for,
//! and tables go back.

use std::error::Error;
use std::io;

/// Gives up what the system can take away, then reads one import: files and network on Linux, and more memory than a decoder
/// may take on Linux and Windows. On macOS nothing is taken away.
///
/// # Errors
///
/// When the process cannot be confined, before it reads anything, or when the connection to the app fails.
pub(crate) fn run() -> Result<(), Box<dyn Error>> {
    sw_process::confine()?.limit_memory(sw_link::MEMORY_MAX)?;
    sw_data::import::serve(&mut io::stdin().lock(), &mut io::stdout().lock())?;
    Ok(())
}
