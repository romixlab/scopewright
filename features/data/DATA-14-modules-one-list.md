---
id: DATA-14
title: Modules in one list
status: wip
summary: Module programs of every contract stand in one list, and one dialog of the app allows them.
code:
  - crates/domain/sw_modules/src
  - crates/domain/sw_programs/src
  - crates/domain/sw_export_programs/src
  - crates/domain/sw_commands/src/export_programs.rs
  - crates/product/scopewright/src/export_modules
tests:
  - crates/domain/sw_programs/src/tests
  - crates/tests/sw_commands_tests/tests/it/export_modules
  - crates/product/scopewright/tests/it/export_modules.rs
  - crates/domain/sw_modules/tests/it
related: [FILE-15, DATA-15, DATA-16]
---

A module is an export format, a reader of files or a step on tables, the app's own or a program in a folder.

- Done: the list of the app's own readers and steps, from which each is started (`InUse`).
- Done: the programs of every contract in one list, with the folders they lie in.
- Done: one dialog that allows a program and one set of grants. What was allowed for exports stays allowed.
- Done: only the person at the app's window allows a program. No command, agent or script can.
