---
id: PLAT-9
title: Layouts
status: wip
summary: "Save and load the whole arrangement by name: windows with size and monitor, tabs, tiles, widget state."
code:
  - crates/commands/sw_layout_commands/src/layouts/mod.rs
  - crates/commands/sw_layout_commands/src/belonging.rs
  - crates/ui/sw_panels/src/opener.rs
  - crates/product/scopewright/src/arrange.rs
  - crates/contracts/sw_layouts_api/src/tiles.rs
  - crates/foundation/sw_layouts/src/tiles.rs
  - crates/domain/sw_tiling/src/lib.rs
  - crates/commands/sw_layout_commands/src/tiling/mod.rs
  - crates/product/scopewright/src/tiler.rs
  - crates/product/sw_scene_ui/src/scene.rs
  - crates/ui/sw_timeline_ui/src/seats.rs
  - crates/foundation/sw_layouts/src/text.rs
  - crates/contracts/sw_layouts_api/src/text.rs
  - crates/commands/sw_layout_commands/src/text.rs
  - crates/product/scopewright/src/kept_desk.rs
  - crates/product/scopewright/src/monitors.rs
  - crates/ui/sw_script_ui/src/layout.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/layouts.rs
  - crates/domain/sw_devices/tests/it/main.rs
  - crates/product/scopewright/tests/it/layouts.rs
  - crates/product/scopewright/tests/it/windows.rs
  - crates/product/scopewright/tests/it/desks.rs
  - crates/foundation/sw_layouts/src/tiles/tests.rs
  - crates/tests/sw_commands_tests/tests/it/tiles.rs
  - crates/product/scopewright/tests/it/tiles.rs
  - crates/product/scopewright/tests/it/script_tour.rs
  - crates/foundation/sw_layouts/tests/it/text.rs
  - crates/tests/sw_commands_tests/tests/it/layout_text.rs
  - crates/product/scopewright/tests/it/layout_text.rs
agents:
  area: views
  can: Arrange the tiles of the window, save or load the arrangement by name, read or set it as one text.
  reach: [layouts.tiles, layouts.text, layouts.list, layouts.save, layouts.load, layouts.open_widget, layouts.close_widget, layouts.export, layouts.import, layouts.current, layouts.replace, layouts.rename, layouts.delete]
  lacks: A saved layout leaves out the panels at the sides.
  words: [split, tab, pop out, window, KDL, monitor]
---

Layouts are files. They name sources by role; pinning a role to one device is optional (`sw_layouts`). Done: layout
files with their widgets, saved, loaded, exported and imported through the `layouts` commands.

- Done: a layout keeps the roles a person named or pinned. A load takes them back; a pinned role waits for its
  device (`sw_layouts::NamedRole`, `Roles::want` in `sw_devices`, `sw_layout_commands/src/layouts/mod.rs`). Tests:
  `sw_commands_tests/tests/it/layouts.rs`, `sw_devices/tests/it/main.rs`.
- Done: a save asks the shell's `Arranger` for its arrangement, waiting at most 2 s; a load hands the layout's
  over (`sw_layout_commands/src/layouts/mod.rs`). Tests: `sw_commands_tests/tests/it/layouts.rs`.
- Done: the app keeps its layouts in its data folder, `layouts/` (`Session::on_files`). Test:
  `scopewright/tests/it/layouts.rs`.
- Done: `layouts.widgets` lists the current layout's widgets; the app opens a tab for each one it gains, built
  from the kinds the `_ui` crates submit (`sw_panels::WidgetKind`, `sw_panels::Opener`). Tests:
  `sw_panels/src/opener.rs`, `sw_commands_tests/tests/it/layouts.rs`.
- Done: the app's arranger keeps the projects in OS windows of their own, by saved path, with where each window
  was; a load opens each one in a window again (`scopewright/src/arrange.rs`). Test:
  `scopewright/tests/it/windows.rs`.
- Done: the arrangement holds the tiles of the project in front in the main window beside the project windows, as
  vhrd_egui's `Shell::arrangement_of` gives them. A load lays out the project in front with them and leaves the
  others' tiles (`scopewright/src/arrange.rs`, `app/opened.rs`). The app answers a save's ask at its next frame.
  Tests: `scopewright/tests/it/windows.rs`, `desks.rs`.
- Done: a widget whose source is in a form no longer read opens without one and the rest of the layout opens as saved
  (`sw_layouts::readable`). A widget can remove itself: its tile and the layout's entry go
  (`sw_panels/src/closing.rs`, `scopewright/src/app/closed.rs`). Of two alike, the one that asked goes. Tests:
  `scopewright/tests/it/project_layout.rs`, `tiles.rs`.
- Done: `layouts.tiles.get` lists each window's splits, tabs and tiles with their shares and sizes. `arrange` does several
  steps as one change of the screen or none: move, set shares, bring to the front, enlarge and put back, pop out. `undo`
  puts the tiles back. The decisions are in `sw_tiling` on the values of `sw_layouts::tiles`; the app tells
  its tiles at each frame and shows the desk it is given (`sw_scene_ui/src/scene.rs`, `scopewright/src/tiler.rs`).
- Done: `layouts.close_widget` closes the widget's tile and answers once it is gone; where an agent works in it, the
  person is asked (`scopewright/src/app/closed.rs`). Test: `scopewright/tests/it/tiles.rs`. An agent or a script closes those
  of the project of its call alone; a widget of another project is refused (`sw_layout_commands/src/belonging.rs`). Test:
  `sw_commands_tests/tests/it/tiles.rs`.
- Done: a load changes the tiles, never where play is. Each timeline hands its playhead, play, speed, follow state and sound to
  the one of the same number in the new layout. The zoom is the layout's. Without a timeline there, play pauses
  (`sw_timeline_ui/src/seats.rs`). Test: `scopewright/tests/it/script_tour.rs`.
- Done: the layout as text, one tree in KDL 2.0: project windows, pages, `row`, `column`, `tabs`, `tile`, OS windows. It reads
  and writes the saved layout itself (`sw_layouts::text`). A track goes by its role and path, so a text fits another project
  of the kind. What a newer version wrote is kept. Limits: 256 KiB, 64 levels, 256 tiles, 64 windows.
- Done: `layouts.text.get`, `check`, `set`, `undo` and `back`. A wrong text changes nothing and the error names its line. A
  terminal that does not run comes stopped and without a command; the window of a project that is not open is left out
  (`sw_layouts/src/text/safe.rs`). The `widget` lines are told, not read.
- Done: a role whose device tells no product is saved and loaded as any other, in a text and in a file.
- Done: the tile "Layout as text" edits it in the editor of the scripts, with the error at its line. Apply, Undo and "Back to
  the layout as it came" are a click each (`sw_script_ui/src/layout.rs`). A tile that the text leaves as it is stays the
  same one (`scopewright/src/kept_desk.rs`). A project window that the text leaves out stays open.
- Done: a window off every monitor comes back to the nearest, for a layout loaded and for one set as text
  (`scopewright/src/monitors.rs`).
- Missing: the panels in the arrangement; closing a tab closes its layout widget; the menu and palette entries.
