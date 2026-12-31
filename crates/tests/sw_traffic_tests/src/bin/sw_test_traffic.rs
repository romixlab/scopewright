//! The module program of live traffic, for the tests.

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    eventfull_pipeline_program::run(sw_traffic_source::module())
}

#[cfg(target_arch = "wasm32")]
fn main() {}
