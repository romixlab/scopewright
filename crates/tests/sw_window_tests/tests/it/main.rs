//! The app's OS windows, measured in a headless compositor as one binary.

#[cfg(target_os = "linux")]
mod apart;
#[cfg(target_os = "linux")]
mod headless;

/// The package's program, which the examples lie beside.
#[cfg(target_os = "linux")]
pub(crate) const PROGRAM: &str = env!("CARGO_BIN_EXE_sw_window_tests");
