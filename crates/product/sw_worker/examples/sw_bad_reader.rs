//! A program whose readers misbehave, confined and served as the worker serves those of the app. For tests/it/readers.rs
//! alone: it is never installed.

#[path = "../tests/it/misbehaving.rs"]
mod misbehaving;

use std::error::Error;
use std::io;

fn main() -> Result<(), Box<dyn Error>> {
    let confined = sw_process::confine()?;
    let limited = move || {
        confined.limit_memory(sw_link::MEMORY_MAX)?;
        Ok(())
    };
    eventfull_table_program::serve_readers_over(misbehaving::readers(), io::stdin(), io::stdout(), limited)?;
    Ok(())
}
