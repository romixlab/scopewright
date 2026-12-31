---
id: TL-272
title: Analysis views keep their project
status: done
summary: A table, histogram or XY view keeps reading its own project's track when another project comes to the front.
code:
  - crates/domain/sw_commands/src/window.rs
  - crates/ui/sw_timeline_ui/src/linked.rs
tests:
  - crates/product/scopewright/tests/it/analysis.rs
  - crates/tests/sw_commands_tests/tests/it/windows.rs
related: [PLAT-68]
agents:
  inside: views keep their project, as anyone expects
---

Analysis views keep their project (bug, fixed): a table, histogram or XY view said its track could not be read once
another project came to the front, since it read the store of the project in front.

- Done: a view reads the store of the open session that holds its run, its own first, then the one in front
  (`sw_commands/src/window.rs` `Commands::holding`, `sw_timeline_ui/src/linked.rs` `Follow`). That session is
  the owner of the view's tile (PLAT-68).
- Tests: `scopewright/tests/it/analysis.rs` (`a_table_keeps_its_project_s_rows_when_another_project_comes_to_the_front`),
  `sw_commands_tests/tests/it/windows.rs`.
