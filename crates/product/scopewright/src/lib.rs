//! Scopewright: the app window.
//!
//! The window is [`App`]: vhrd_egui's app shell with the four [`pages`] in the left panel, the Sources tree beside
//! them and the inspector on the right (PLAT-2). It runs with the [`Layered`] settings (PLAT-18). Every panel shares the window's
//! [`Session`]: the command API behind its gate. `main.rs` parses the command line, starts the log ([`logging`]) and opens it.
//! The crate started from the `vhrd_egui` app template; `ve_app.json` records the template version and answers
//! for later upgrades.

pub mod app;
mod arrange;
mod decoders;
mod edit;
mod inputs;
#[cfg(not(target_arch = "wasm32"))]
pub mod logging;
mod own_layout;
mod own_tabs;
pub mod pages;
mod project_window;
mod puck;
mod record;
#[cfg(not(target_arch = "wasm32"))]
pub mod runtime;
pub mod session;
pub mod settings;
#[cfg(unix)]
mod stop;
#[cfg(not(target_arch = "wasm32"))]
pub mod updates;
mod window;

pub use app::{App, options};
pub use session::Session;
pub use settings::{Layered, Sources};

/// The version, commit and time of this build, for `--version` and the top bar's badge.
#[must_use]
pub fn build_info() -> ve_basics::BuildInfo {
    ve_basics::build_info!()
}

/// Window class and storage id. Matches `StartupWMClass` in `deploy/scopewright.desktop`, so the taskbar
/// shows the right icon, and names the folder eframe keeps `app.ron` in.
pub const APP_ID: &str = "scopewright";

/// The Windows AppUserModelID of the window and of the Start menu entry the installer makes
/// (`deploy/scopewright.iss`), so the taskbar groups and pins the window under that entry and not under the
/// release's own program, whose path changes with every release.
pub const APP_USER_MODEL_ID: &str = "VHRD.Scopewright";

/// Name shown in the title bar and the launcher.
pub const DISPLAY_NAME: &str = "Scopewright";

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_actors_ui as _;
use sw_adc as _;
use sw_audio_in_ui as _;
use sw_can_ui as _;
use sw_decode_dbc as _;
use sw_decode_ui as _;
use sw_devices_ui as _;
use sw_gpio_ui as _;
use sw_i2c_ui as _;
use sw_import_ui as _;
use sw_log_ui as _;
use sw_net_ui as _;
use sw_portwright_ui as _;
use sw_regmap_ui as _;
use sw_timeline_ui as _;
use sw_tree_ui as _;
use sw_uart_ui as _;
