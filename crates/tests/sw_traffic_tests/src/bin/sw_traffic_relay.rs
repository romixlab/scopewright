//! The app as the relay of a module, for the tests: it confines itself and becomes the module.

#[cfg(not(target_arch = "wasm32"))]
#[expect(clippy::print_stderr, reason = "the relay's one error, as the app prints it")]
fn main() -> std::process::ExitCode {
    // the first argument is the command of the relay
    let error = eventfull_module_host::relay_main(std::env::args_os().skip(2));
    eprintln!("{error}");
    std::process::ExitCode::FAILURE
}

#[cfg(target_arch = "wasm32")]
fn main() {}
