//! Scopewright: the app window.
//!
//! The window is [`App`]: vhrd_egui's app shell with the four [`pages`] in the left panel, the Sources tree beside
//! them and the inspector on the right (PLAT-2). Every panel shares the window's [`Session`]: the command API
//! behind its gate. `main.rs` only parses `--version`, starts the log ([`logging`]) and opens it.
//! The crate started from the `vhrd_egui` app template; `ve_app.json` records the template version and answers
//! for later upgrades.

pub mod app;
#[cfg(not(target_arch = "wasm32"))]
pub mod logging;
pub mod pages;
pub mod session;

pub use app::{App, options};
pub use session::Session;

/// Window class and storage id. Matches `StartupWMClass` in `deploy/scopewright.desktop`, so the taskbar
/// shows the right icon, and names the folder eframe keeps `app.ron` in.
pub const APP_ID: &str = "scopewright";

/// Name shown in the title bar and the launcher.
pub const DISPLAY_NAME: &str = "Scopewright";

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_actors_ui as _;
use sw_adc as _;
use sw_can_ui as _;
use sw_decode as _;
use sw_decode_bq769x2 as _;
use sw_decode_dbc as _;
use sw_decode_ui as _;
use sw_decode_usb_pd as _;
use sw_devices_ui as _;
use sw_gpio_ui as _;
use sw_i2c_ui as _;
use sw_import_ui as _;
use sw_log_ui as _;
use sw_net_ui as _;
use sw_portwright_ui as _;
use sw_regmap_ui as _;
#[cfg(not(target_arch = "wasm32"))]
use sw_serve as _;
use sw_timeline_ui as _;
use sw_tree_ui as _;
use sw_uart_ui as _;
