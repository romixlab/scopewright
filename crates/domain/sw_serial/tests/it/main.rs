//! Serial ports served as devices, over pairs of pseudo-terminals: no port of the PC the tests run on is listed or opened.

#[cfg(target_os = "linux")]
mod bench;
#[cfg(target_os = "linux")]
mod line;
#[cfg(target_os = "linux")]
mod plugging;
