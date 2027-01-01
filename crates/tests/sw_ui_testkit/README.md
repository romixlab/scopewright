# sw_ui_testkit

The headless UI harness: a window with the app's theme, fixed build info, image snapshots.

Layer `tests`. Holds `snapshot_options()`, which every image snapshot test passes to `snapshot_options`, so a PNG
made on x86 passes on aarch64 and the other way round. `Calls` settles a panel's calls by hand each frame;
`Calls::settle_with` also waits for the session's background work on `sw_commands::SettledTasks`, so a frame count
decides a test the same on a fast machine and a slow one. `settled_with` builds a panel's harness that does both
each frame. `GpuRest` waits, when it goes, until a software GPU has drawn all it was given: a test
that ends while one still compiles a shader ends with a segmentation fault. The windows of `sw_panel_testkit` hold one.
