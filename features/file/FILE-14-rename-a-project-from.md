---
id: FILE-14
title: Rename a project from its tab
status: done
summary: Double-click on a project tab (or F2) edits its name in place, Enter keeps, Esc drops; the timeline's title shows the project's name.
code:
  - crates/commands/sw_commands/src/renaming.rs
  - crates/ui/sw_session_ui/src/tabs
tests:
  - crates/tests/sw_commands_tests/tests/it/rename.rs
  - crates/product/scopewright/tests/it/projects.rs
agents:
  area: project
  can: Rename a project, a saved one on the disk too.
  reach: [session.project.rename]
  words: [name, title]
---

An untitled project just takes the name; a saved one is renamed on disk, refused with why when the name is taken, holds
a path separator, the project is read-only, a comparison, or open in another session.

- Done: `session.project.rename` (`sw_session_api`, `sw_commands/src/renaming.rs`); the tab's `renamable` edit
  (vhrd_egui CHR-59, `sw_session_ui/src/tabs/`); `Timeline` title follows `session_name`. Tests:
  `sw_commands_tests/tests/it/rename.rs`, `scopewright/tests/it/projects.rs`.
