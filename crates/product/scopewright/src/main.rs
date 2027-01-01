//! Entry point. The program is in `desktop`; a browser starts the app from `sw_web`, so for wasm32 this one is empty.

// Hide the console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_arch = "wasm32"))]
mod agent;
#[cfg(not(target_arch = "wasm32"))]
mod call_cli;
#[cfg(not(target_arch = "wasm32"))]
mod chart_cli;
#[cfg(not(target_arch = "wasm32"))]
mod check_cli;
#[cfg(not(target_arch = "wasm32"))]
mod cli;
#[cfg(not(target_arch = "wasm32"))]
mod config;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
mod display;
#[cfg(not(target_arch = "wasm32"))]
mod export_cli;
#[cfg(not(target_arch = "wasm32"))]
mod guide_cli;
#[cfg(not(target_arch = "wasm32"))]
mod install;
#[cfg(not(target_arch = "wasm32"))]
mod link_cli;
#[cfg(not(target_arch = "wasm32"))]
mod script_cli;
#[cfg(not(target_arch = "wasm32"))]
mod self_skill;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod skill;
#[cfg(not(target_arch = "wasm32"))]
mod told;

/// The key lines of `deploy/release-keys/{release,backup}.pub`, when the build had both (`build.rs`), and of
/// `nightly.pub` beside them, when it is there: the binary reads them once and hands them to the updater. The first two also
/// count for the signatures of module programs.
#[cfg(not(target_arch = "wasm32"))]
const RELEASE_KEYS: Option<scopewright::updates::KeyTexts<'_>> = match (option_env!("SW_RELEASE_KEY"), option_env!("SW_BACKUP_KEY")) {
    (Some(release), Some(backup)) => Some(scopewright::updates::KeyTexts { release, backup, nightly: option_env!("SW_NIGHTLY_KEY") }),
    _ => None,
};

/// The list of withdrawn module programs and its signature, of `deploy/withdrawn-modules`, where the build had both
/// (`build.rs`). It counts only where one of the first two keys above signed it.
#[cfg(not(target_arch = "wasm32"))]
const WITHDRAWN_MODULES: Option<(&str, &str)> = include!(concat!(env!("OUT_DIR"), "/withdrawn.rs"));

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    desktop::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
