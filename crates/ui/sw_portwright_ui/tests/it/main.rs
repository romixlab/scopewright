//! Portwright's panels, headless through `egui_kittest`, on Portwright's own mock behind the command API and its gate.
//!
//! One module per panel. After an intended visual change: `just snapshots`, then commit the PNG under
//! `tests/snapshots/`.

mod asking;
mod auto_off;
mod farm;
mod info;
mod inputs;
mod live;
mod meter;
mod older;
mod pd;
mod pins;
mod power;
mod settings;

// links the panels, which submit their widget kinds
use sw_portwright_ui as _;
