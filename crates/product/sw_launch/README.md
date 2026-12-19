# sw_launch

The launcher of an installed Scopewright, the binary `scopewright-launch`. Every release package carries it beside
the app's program `scopewright`. An install places it at the stable place, `~/.local/bin/scopewright` on Linux and
`Scopewright.exe` in the install folder on Windows. It starts the current release of the install and falls back to
the last good one when a release on trial fails to start.

The launcher is vhrd_egui's `ve_launch`: plain `std`, no other dependency. This crate names the app's program and
the arguments that start it as a command (`--version`, `mcp`, `config`, `check`) and not as the window.

Layer `product`.
