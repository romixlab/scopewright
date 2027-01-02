---
id: PLAT-67
title: Save goes where Open projects folder looks
status: done
summary: Save of an untitled session wrote without asking, and a project reopened from File, Recent saved into `untitled/`, outside the projects folder.
code:
  - crates/commands/sw_commands/src/project.rs
  - crates/product/scopewright/src/window.rs
  - crates/ui/sw_session_ui/src/keep/mod.rs
  - crates/commands/sw_commands/src/suggest.rs
related: [PLAT-20]
agents:
  inside: where Save puts an untitled project, told by PLAT-8
---

On 0.31.0 Save of an untitled session wrote without asking, and one opened back from File, Recent (an autosave, PLAT-20)
kept its file in `untitled/` as its own: Save wrote there, outside the projects folder that Open projects folder shows.

- Done: a project opened from the untitled folder stays untitled, its file a scratch file
  (`sw_commands/src/project.rs`, `memory.rs`). Save of an untitled session asks the save dialog as Save as does
  (`scopewright/src/window.rs`, `sw_session_ui/src/keep/mod.rs`); `session.project.suggest_path` makes the
  projects folder, so the dialog opens in it on Windows too (`sw_commands/src/suggest.rs`).
- Done: a session opened back counts as unsaved while it holds anything, so a close asks before its file goes.
- Tests: `recover::a_recovered_session_stays_untitled_and_saves_only_into_the_projects_folder` (`sw_commands`),
  `projects::save_of_an_untitled_session_asks_the_dialog_in_the_projects_folder` (`scopewright`).
