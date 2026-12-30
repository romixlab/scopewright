//! The steps for Raman spectra as a program of their own (DATA-22).

use std::process::ExitCode;

fn main() -> ExitCode {
    eventfull_table_program::run_steps(sw_raman::module())
}
