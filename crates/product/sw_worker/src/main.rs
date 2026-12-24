//! The program of a decoder worker: it serves its host until the host is done or goes.

use std::error::Error;
use std::process::ExitCode;

fn main() -> ExitCode {
    match serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Gives up files, network and more memory than a decoder may take, then serves.
fn serve() -> Result<(), Box<dyn Error>> {
    sw_process::confine()?.limit_memory(sw_link::MEMORY_MAX)?;
    sw_link::serve(sw_worker::DECODERS, &mut std::io::stdin().lock(), &mut std::io::stdout().lock())?;
    Ok(())
}
