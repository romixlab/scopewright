//! Portwright's panels, headless through `egui_kittest`, on Portwright's own mock behind the command API and its gate.
//!
//! One module per panel. After an intended visual change: `just snapshots`, then commit the PNG under
//! `tests/snapshots/`.

mod meter;

// links the panels, which submit their widget kinds
use sw_portwright_ui as _;
