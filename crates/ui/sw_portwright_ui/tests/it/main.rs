//! Portwright's panels, headless through `egui_kittest`, on Portwright's own mock behind the command API and its gate.
//!
//! One module per panel. After an intended visual change: `just snapshots`, then commit the PNG under
//! `tests/snapshots/`.

mod asking;
mod info;
mod inputs;
mod meter;
mod pd;
mod pins;
mod power;
mod settings;

// links the panels, which submit their widget kinds
use sw_portwright_ui as _;

// For the tests to come; each `as _` goes once a test names the crate.
use sw_mock_portwright as _;
