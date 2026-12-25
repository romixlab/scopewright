//! Scopewright: the app window.
//!
//! The window is [`App`]: vhrd_egui's app shell with the four [`pages`] in the left panel, the Record panel beside
//! them and the inspector on the right (PLAT-2). It runs with the [`Layered`] settings (PLAT-18). Every panel shares the window's
//! [`Session`]: the command API behind its gate. `main.rs` parses the command line, starts the log ([`logging`]) and opens it.
//! The crate started from the `vhrd_egui` app template; `ve_app.json` records the template version and answers
//! for later upgrades.

mod agent_panel;
pub mod app;
mod areas;
mod arrange;
mod context;
mod decoders;
mod drawing;
mod edit;
mod inputs;
mod lasso;
#[cfg(not(target_arch = "wasm32"))]
pub mod logging;
mod look;
mod names;
mod own_layout;
mod own_tabs;
pub mod pages;
mod pictures;
mod project_app;
mod project_window;
mod puck;
mod reach;
mod record;
mod record_panel;
#[cfg(not(target_arch = "wasm32"))]
pub mod runtime;
mod scene;
pub mod session;
pub mod settings;
mod shells;
mod sound;
mod starts;
#[cfg(unix)]
mod stop;
#[cfg(not(target_arch = "wasm32"))]
pub mod updates;
mod window;

pub use app::{App, options, options_saving};
pub use drawing::{Drawing, Refused};
pub use names::{APP_ID, APP_USER_MODEL_ID, DISPLAY_NAME};
pub use session::Session;
pub use settings::{Layered, Sources};
pub use shells::ICON_PNG;

/// The version, commit and time of this build, for `--version` and the top bar's badge.
#[must_use]
pub fn build_info() -> ve_basics::BuildInfo {
    ve_basics::build_info!()
}

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_actors_ui as _;
use sw_adc as _;
use sw_areas_ui as _;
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
use sw_report as _;
use sw_timeline_ui as _;
use sw_tree_ui as _;
use sw_uart_ui as _;
// the window of a bug report (PLAT-80)
use ve_report as _;
use ve_report_ui as _;
