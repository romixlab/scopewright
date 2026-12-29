//! The program of the decoder worker, of a script's process and of an import's. It serves its host until that is done or goes.

mod import;

use std::error::Error;
use std::io;
use std::process::ExitCode;
use std::sync::Arc;
use sw_script_process::Leash;
use sw_script_rhai::Rhai;

fn main() -> ExitCode {
    let served = match std::env::args_os().nth(1) {
        Some(arg) if arg == sw_script_process::SCRIPT_ARG => script(),
        Some(arg) if arg == sw_data::import::IMPORT_ARG => import::text(),
        Some(arg) if arg == sw_data::import::READERS_ARG => import::readers(),
        _ => decoders(),
    };
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Gives up files, network and more memory than a decoder may take, then serves decoders.
fn decoders() -> Result<(), Box<dyn Error>> {
    sw_process::confine()?.limit_memory(sw_link::MEMORY_MAX)?;
    sw_link::serve(sw_worker::DECODERS, &mut io::stdin().lock(), &mut io::stdout().lock())?;
    Ok(())
}

/// Gives up files and network, then runs one script; its memory is limited once its threads are there.
#[expect(clippy::exit, reason = "the app is gone, and a script that computes gives no other end")]
fn script() -> Result<(), Box<dyn Error>> {
    let confined = sw_process::confine()?;
    let leash = Leash {
        limit_memory: Box::new(move |room| {
            confined.limit_memory(room)?;
            Ok(())
        }),
        app_gone: Box::new(|| std::process::exit(0)),
    };
    sw_script_process::serve(Arc::new(Rhai), io::stdin(), io::stdout(), leash)?;
    Ok(())
}
