//! The program of a decoder worker: it serves its host until the host is done or goes.

use std::process::ExitCode;

fn main() -> ExitCode {
    let served = sw_link::serve(sw_worker::DECODERS, &mut std::io::stdin().lock(), &mut std::io::stdout().lock());
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
