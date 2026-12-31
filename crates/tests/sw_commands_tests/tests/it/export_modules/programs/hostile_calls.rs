//! A program whose menu entries call it and which breaks the contract in one way for each call (DATA-26).
//! A browser starts no programs, so there it does nothing.

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    eventfull_call_trial::run_hostile()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
