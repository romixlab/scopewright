---
id: FILE-12
title: "File menu: Save as…, projects folder, Recent"
status: done
summary: The File menu saves through the system's dialog, shows the projects folder, and lists recent saved and autosaved projects to open.
code:
  - crates/domain/sw_commands/src/recent.rs
  - crates/ui/sw_session_ui/src/projects
  - crates/ui/sw_session_ui/src/open/native.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/recover.rs
  - crates/product/scopewright/tests/it/projects.rs
related: [PLAT-20]
---

File, Save as… shows the system's save dialog (name and folder, filled with the suggested free name in the projects
folder); File, Open projects folder shows that folder in the system's file manager; File, Recent lists the saved
projects and the autosaved untitled ones (PLAT-20 spills), each marked which it is, newest first, a click opens one.

- Done: `session.recent` and `session.open_projects_folder` (`sw_session_api`, `sw_commands/src/recent.rs`);
  `Picker::save` and the Save as… action (`sw_session_ui/src/projects/`, `open/native.rs`); the Recent submenu on
  vhrd_egui's dynamic menu entries (CHR-54, `Projects::menu`). Tests: `sw_commands_tests/tests/it/recover.rs`,
  `scopewright/tests/it/projects.rs`.
