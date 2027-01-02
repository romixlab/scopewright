//! The crate's integration tests as one binary.

#[cfg(windows)]
mod installer;
#[cfg(target_os = "linux")]
mod module_signing;
#[cfg(target_os = "linux")]
mod nightly;
#[cfg(target_os = "linux")]
mod nightly_signing;
