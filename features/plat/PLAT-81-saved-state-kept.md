---
id: PLAT-81
title: Saved state kept across versions
status: done
summary: What a person set up survives an update; a saved part that does not read costs only itself, and its old value is kept.
agents:
  inside: how the state of the window survives an update
---

- A widget that does not read keeps its place and its saved data. Its tile says so and offers to start it afresh.
- Of a widget, the app's settings (`app::Settings`) or the shell's look that reads in part, only the fields that do not
  are not used. One message on the bottom bar names them, once.
- What a newer version saved and this one does not know stays in the save, so going back a version loses nothing.
- A state file that was cut short loses only its damaged entries.
- The reading is in vhrd_egui (CHR-72, WID-28, PLT-28); a raised layout version needs `ShellOptions::migrate_layout`.
- Tests: `scopewright/tests/it/saved.rs` reads what 0.36.1 and 0.37.0-beta.2 wrote, in `tests/fixtures/saved/`: the
  storage of the app and the state of every widget. A released widget without a fixture fails the test.
- `egui-0.36.json` there is the state of an app on egui 0.36, with egui's own memory: a tile in a window of its own, the
  open side panel and the theme. All of it opens on egui 0.38. The place of the main window, open headers and scroll
  offsets do not: egui keeps them in another form since.
