//! The reader of an import: a text comes in from the app and a table goes back (DATA-6), or the app asks the readers of any
//! file as a module (DATA-15).

use std::error::Error;
use std::io;

/// Gives up what the system can take away, then reads one text: files and network on Linux, and more memory than a decoder
/// may take on Linux and Windows. On macOS nothing is taken away.
///
/// # Errors
///
/// When the process cannot be confined, before it reads anything, or when the connection to the app fails.
pub(crate) fn text() -> Result<(), Box<dyn Error>> {
    sw_process::confine()?.limit_memory(sw_link::MEMORY_MAX)?;
    sw_data::import::serve(&mut io::stdin().lock(), &mut io::stdout().lock())?;
    Ok(())
}

/// Gives up the same, then serves the readers of the app as a module over its input and output.
///
/// The link opens after that and needs nothing back: its threads read and write the two pipes that are there, and its
/// runtime has a clock but no input and output of its own, which would need an epoll and a pair of sockets. Memory comes
/// last, once the threads run and before a byte is read: the system counts their stacks.
///
/// # Errors
///
/// When the process cannot be confined, before it reads anything, or when the connection to the app fails.
pub(crate) fn readers() -> Result<(), Box<dyn Error>> {
    let confined = sw_process::confine()?;
    let limited = move || {
        confined.limit_memory(sw_link::MEMORY_MAX)?;
        Ok(())
    };
    eventfull_table_program::serve_readers_over(sw_readers::built_in(), io::stdin(), io::stdout(), limited)?;
    Ok(())
}
