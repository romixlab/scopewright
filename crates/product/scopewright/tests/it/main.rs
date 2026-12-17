//! The crate's integration tests as one binary: each module is one area.

mod agents;
#[cfg(unix)]
mod agents_socket;
mod devices;
mod keep;
mod layouts;
mod log;
mod open;
mod pages;
mod settings;
mod ui;
