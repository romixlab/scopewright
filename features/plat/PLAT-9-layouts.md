---
id: PLAT-9
title: Layouts
status: wip
summary: "Save and load the whole arrangement by name: windows with size and monitor, tabs, tiles, widget state."
code:
  - crates/domain/sw_commands/src/layouts.rs
  - crates/ui/sw_panels/src/opener.rs
  - crates/product/scopewright/src/arrange.rs
tests:
  - crates/domain/sw_commands/tests/it/layouts.rs
  - crates/domain/sw_devices/tests/it/main.rs
  - crates/product/scopewright/tests/it/layouts.rs
  - crates/product/scopewright/tests/it/windows.rs
  - crates/product/scopewright/tests/it/desks.rs
---

Layouts are files. They name sources by role; pinning a role to one device is optional (`sw_layouts`). Done: layout
files with their widgets, saved, loaded, exported and imported through the `layouts` commands.

- Done: a layout keeps the roles a person named or pinned. A load takes them back; a pinned role waits for its
  device (`sw_layouts::NamedRole`, `Roles::want` in `sw_devices`, `sw_commands/src/layouts.rs`). Tests:
  `sw_commands/tests/it/layouts.rs`, `sw_devices/tests/it/main.rs`.
- Done: a save asks the shell's `Arranger` for its arrangement, waiting at most 2 s; a load hands the layout's
  over (`sw_commands/src/layouts.rs`). Tests: `sw_commands/tests/it/layouts.rs`.
- Done: the app keeps its layouts in its data folder, `layouts/` (`Session::on_files`). Test:
  `scopewright/tests/it/layouts.rs`.
- Done: `layouts.widgets` lists the current layout's widgets; the app opens a tab for each one it gains, built
  from the kinds the `_ui` crates submit (`sw_panels::WidgetKind`, `sw_panels::Opener`). Tests:
  `sw_panels/src/opener.rs`, `sw_commands/tests/it/layouts.rs`.
- Done: the app's arranger keeps the projects in OS windows of their own, by saved path, with where each window
  was; a load opens each one in a window again (`scopewright/src/arrange.rs`). Test:
  `scopewright/tests/it/windows.rs`.
- Done: the arrangement holds the tiles of the project in front in the main window beside the project windows, as
  vhrd_egui's `Shell::arrangement_of` gives them. A load lays out the project in front with them and leaves the
  others' tiles (`scopewright/src/arrange.rs`, `app/opened.rs`). The app answers a save's ask at its next frame.
  Tests: `scopewright/tests/it/windows.rs`, `desks.rs`.
- Done: a widget whose source is in a form no longer read opens without one and the rest of the layout opens as saved
  (`sw_layouts::readable`). A widget can remove itself: its tile and the layout's entry go
  (`sw_panels/src/closing.rs`, `scopewright/src/app/closed.rs`). Test: `scopewright/tests/it/project_layout.rs`.
- Missing: the panels in the arrangement; closing a tab closes its layout widget; the menu and palette entries.
