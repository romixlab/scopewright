---
id: FILE-12
title: "File menu: Save as…, projects folder, Recent"
status: done
summary: The File menu saves through the system's dialog, shows the projects folder, and lists recent saved and autosaved projects to open.
code:
  - crates/commands/sw_commands/src/recent.rs
  - crates/commands/sw_commands/src/opened_elsewhere.rs
  - crates/ui/sw_session_ui/src/projects
  - crates/ui/sw_session_ui/src/open/native.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/recover.rs
  - crates/product/scopewright/tests/it/projects.rs
related: [PLAT-20]
agents:
  area: project
  can: List the recent projects to open again, and show the projects folder in the file manager.
  reach: [session.recent, session.open_projects_folder]
  lacks: An agent's list leaves out projects opened from other folders.
  words: [history, last opened]
---

File, Save as… shows the system's save dialog (name and folder, filled with the suggested free name in the projects
folder); File, Open projects folder shows that folder in the system's file manager; File, Recent lists the saved
projects and the autosaved untitled ones (PLAT-20 spills), each marked which it is, newest first, a click opens one.

- Done: `session.recent` and `session.open_projects_folder` (`sw_session_api`, `sw_commands/src/recent.rs`);
  `Picker::save` and the Save as… action (`sw_session_ui/src/projects/`, `open/native.rs`); the Recent submenu on
  vhrd_egui's dynamic menu entries (CHR-54, `Projects::menu`). Tests: `sw_commands_tests/tests/it/recover.rs`,
  `scopewright/tests/it/projects.rs`.
- Done: a project the person opened from outside the projects folder, by the command line, a dialog or a drop, is listed too,
  while its file is there. `recent/opened.json` in the app's data keeps the last 64 (`sw_commands/src/opened_elsewhere.rs`).
  An agent or a script gets the projects folder and the untitled ones alone. Tests: in `opened_elsewhere.rs`,
  `sw_commands_tests/tests/it/recover.rs`, `scopewright/tests/it/projects.rs`.
- Left: a project saved outside the projects folder is listed only once it was opened from there.
