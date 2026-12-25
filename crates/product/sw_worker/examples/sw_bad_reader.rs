//! A program whose readers misbehave, confined and served as the worker serves those of the app. For tests/it/readers.rs
//! alone: it is never installed.

use std::error::Error;
use std::io;

fn main() -> Result<(), Box<dyn Error>> {
    sw_process::confine()?.limit_memory(sw_link::MEMORY_MAX)?;
    let readers = eventfull_table_trial::faulty_readers();
    let id = readers.shape().map_err(|error| format!("the readers do not describe themselves: {error}"))?.module;
    sw_data::import::serve_module(&id, &readers, &mut io::stdin().lock(), &mut io::stdout().lock())?;
    Ok(())
}
