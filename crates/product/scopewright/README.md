# scopewright

The Scopewright binary and its window: the top bar with build info, saved settings, and the startup crash guard.
`main.rs` parses `--version`, starts the log and opens the window; everything else is in the library.

The app's own log is a logweaver project, `logs/scopewright` under the data folder (`~/.local/share/scopewright` on
Linux), one file a day, kept for 14 days. `LOGWEAVER_LOG=info,sw_commands=debug` selects what is recorded; `RUST_LOG`
selects what of the libraries' `tracing` events the console prints.

`ve_app.json` records the vhrd_egui app template version this crate started from, for later template upgrades.
