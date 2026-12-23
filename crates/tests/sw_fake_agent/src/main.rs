//! A program that behaves like an agent in a tile: see the crate's README.

#[cfg(not(target_arch = "wasm32"))]
mod talk;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    talk::run()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
