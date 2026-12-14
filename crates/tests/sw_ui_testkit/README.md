# sw_ui_testkit

The headless UI harness: a window with the app's theme, fixed build info, image snapshots.

Layer `tests`. Holds `snapshot_options()`, which every image snapshot test passes to `snapshot_options`, so a PNG
made on x86 passes on aarch64 and the other way round. The harness itself is not written yet.
