//! The reader of LabSpec files as a program of its own (DATA-13).

use std::process::ExitCode;

fn main() -> ExitCode {
    eventfull_table_program::run_readers(sw_readers::labspec_alone())
}
