# scopewright

The Scopewright binary and its window: the top bar with build info, saved settings, and the startup crash guard.
`main.rs` parses `--version`, sets up logging and opens the window; everything else is in the library.

`ve_app.json` records the vhrd_egui app template version this crate started from, for later template upgrades.
