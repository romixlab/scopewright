//! Scopewright: the app window.
//!
//! The window is [`App`]; `main.rs` only parses `--version`, sets up logging and opens it. The crate started from
//! the `vhrd_egui` app template; `ve_app.json` records the template version and answers for later upgrades.

pub mod app;

pub use app::App;

/// Window class and storage id. Matches `StartupWMClass` in `deploy/scopewright.desktop`, so the taskbar
/// shows the right icon, and names the folder eframe keeps `app.ron` in.
pub const APP_ID: &str = "scopewright";

/// Name shown in the title bar and the launcher.
pub const DISPLAY_NAME: &str = "Scopewright";
