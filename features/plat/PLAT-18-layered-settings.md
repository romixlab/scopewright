---
id: PLAT-18
title: Layered settings
status: done
summary: Settings come from the defaults, `/etc/scopewright/scopewright.toml`, `~/.config/scopewright/scopewright.toml`, the nearest project `scopewright.toml` (or `--config FILE`), the `SCOPEWRIGHT_*` variables and `--set KEY=VALUE`, the later over the earlier.
code:
  - crates/product/scopewright/src/config.rs
  - crates/product/scopewright/src/settings.rs
agents:
  area: project
  can: Show each setting of the app with its value and origin, and check the settings files.
  reach: [scopewright config show, scopewright config schema, scopewright check, window]
  lacks: Most settings have no command, so the person changes them in the Settings window.
  words: [configuration, preferences, toml]
---

They load through vhrd_cli's `vc_settings`; `sw_settings` declares them, each with its default and doc line (`Settings`,
`McpSettings`).

- `scopewright config show [KEY] [--origin] [--json] [--project PATH|NAME]` prints them with where each value came from;
  `config schema` prints the JSON Schema; `check` refuses unknown keys and bad values (`scopewright/src/config.rs`).
- The window starts without a bad value and says so in the bottom bar. Settings > Agents shows each setting with
  its origin and writes a change into the user file, keeping its comments; a setting a later layer decides is off
  with the reason; the rows are vhrd_egui's `ve_settings` (`scopewright/src/settings.rs`). A change to `mcp`
  opens the agents' socket again.
- Files of older versions read as they were: `sw_settings/tests/it` holds one of 0.35.0, 0.36.1 and 0.37.0-beta.2.
- A project has a layer of its own, over the person's settings (DATA-11).
