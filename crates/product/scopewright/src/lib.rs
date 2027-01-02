//! Scopewright: the app window.
//!
//! The window is [`App`]: vhrd_egui's app shell with the four [`pages`] in the left panel, the Record panel beside
//! them and the inspector on the right (PLAT-2). It runs with the [`Layered`] settings (PLAT-18). Every panel shares the window's
//! [`Session`]: the command API behind its gate. `main.rs` parses the command line, starts the log ([`logging`]) and opens it.
//! The crate started from the `vhrd_egui` app template; `ve_app.json` records the template version and answers
//! for later upgrades.

mod agent_panel;
mod agent_tiles;
mod always;
mod anchor;
pub mod app;
mod areas;
mod arrange;
mod cards;
mod data_import;
mod data_outside;
mod data_page;
mod dbc;
mod decoders;
mod drawing;
mod edit;
mod example_data;
pub mod export_modules;
mod inputs;
mod keep_now;
mod kept_desk;
mod links;
#[cfg(not(target_arch = "wasm32"))]
pub mod logging;
mod look;
mod models;
mod monitors;
mod names;
mod own_layout;
mod own_tabs;
pub mod pages;
mod project_app;
mod project_settings;
mod project_window;
mod puck;
mod reach;
mod record;
mod record_panel;
mod report;
#[cfg(not(target_arch = "wasm32"))]
pub mod runtime;
pub mod session;
pub mod settings;
mod sharing;
mod shells;
mod skill_page;
mod sound;
#[cfg(not(target_arch = "wasm32"))]
mod start_keeper;
mod starts;
#[cfg(unix)]
mod stop;
mod storage_page;
mod terminals;
mod tile_picture;
mod tiler;
mod undo;
#[cfg(not(target_arch = "wasm32"))]
pub mod updates;
mod window;

pub use app::{App, options, options_saving};
pub use data_outside::{Clipboard, Pasted};
pub use drawing::{Drawing, Refused};
pub use links::{AGREE_TITLE, DONT_OPEN, FIND, LINK_FIELD, MISSING_TITLE, OPEN_IT, TYPE_TITLE};
pub use names::{APP_ID, APP_USER_MODEL_ID, DISPLAY_NAME, build_info};
pub use report::ReportFacts;
pub use session::Session;
pub use settings::{Layered, Sources};
pub use shells::ICON_PNG;
pub use sw_api::sw_session_api::DemoKind;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_actors_ui as _;
use sw_adc as _;
use sw_camera_ui as _;
use sw_can_ui as _;
use sw_chart_ui as _;
use sw_decode_ui as _;
use sw_devices_ui as _;
use sw_gpio_ui as _;
use sw_i2c_ui as _;
use sw_import_ui as _;
use sw_logic_ui as _;
use sw_net_ui as _;
use sw_portwright_ui as _;
use sw_regmap_ui as _;
#[cfg(not(target_arch = "wasm32"))]
use sw_spectrum_ui as _;
use sw_spi_ui as _;
use sw_timeline_ui as _;
use sw_traffic_ui as _;
use sw_tree_ui as _;
