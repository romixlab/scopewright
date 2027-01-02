# sw_window_tests

The tests of the app in several OS windows (PLAT-8): each runs the app in a headless sway and measures how often each
of its windows draws.

Layer `tests`. The app is a dev-dependency: the examples `windows_apart` and `tiles_apart` start it with windows that
count their frames and print the counts, and `tests/it/apart.rs` reads them. The package's own program does nothing but
lie beside the examples, for cargo tells a test where a program is and not where an example is. Without sway or a GPU
the tests say so and pass.
