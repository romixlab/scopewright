//! Live traffic of this PC as a program of its own (NET-8).

use std::process::ExitCode;

fn main() -> ExitCode {
    eventfull_pipeline_program::run(sw_traffic_source::module())
}
