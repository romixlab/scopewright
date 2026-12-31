---
id: PLAT-46
title: Projects in `~/Scopewright`
status: done
summary: "Saved projects and untitled spills lie in `~/Scopewright/projects` and `~/Scopewright/untitled` (Windows: `%USERPROFILE%\\Scopewright`); settings, logs, sounds and layouts stay in the data folder."
code:
  - crates/product/scopewright/src/session.rs
agents:
  inside: where projects lie on the disk, told by FILE-12
---

At the first start on this layout, what lay under the data folder moves there with a notice; a name already there is
never overwritten, the old one stays and is listed in the notice; a second start moves nothing.

- Code: `sw_paths` (`Folders::split`, `this_user_folder`, `migrate_projects`), `scopewright/src/session.rs`
  (`project_folders`). Tests: `sw_paths` unit tests.
