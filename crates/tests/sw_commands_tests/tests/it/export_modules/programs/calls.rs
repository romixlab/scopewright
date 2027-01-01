//! A program whose menu entries call it, for the tests of those calls (DATA-26): it does what it should.
//! A browser starts no programs, so there it does nothing.

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    eventfull_call_program::run_calls(eventfull_call_trial::honest())
}

#[cfg(target_arch = "wasm32")]
fn main() {}
