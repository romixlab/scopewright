---
id: DATA-14
title: Modules in one list
status: wip
summary: Module programs of every contract stand in one list, and one dialog of the app allows them.
code:
  - crates/domain/sw_modules/src
  - crates/domain/sw_programs/src
  - crates/domain/sw_export_programs/src
  - crates/commands/sw_commands/src/export_programs.rs
  - crates/product/scopewright/src/export_modules
tests:
  - crates/domain/sw_programs/src/tests
  - crates/tests/sw_commands_tests/tests/it/export_modules
  - crates/product/scopewright/tests/it/export_modules.rs
  - crates/domain/sw_modules/tests/it
related: [FILE-15, DATA-15, DATA-16, DATA-23, DATA-24]
agents:
  area: modules
  can: List module programs with the formats, readers and steps they add, and those not yet allowed.
  reach: [data.importers, data.steps.list, session.exports.modules, data.steps.readers]
  lacks: Only the person can allow a module, in Settings.
  words: [plugin, extension]
---

A module is an export format, a reader of files or a step on tables, the app's own or a program in a folder.

- Done: the list of the app's own readers and steps, from which each is started (`InUse`).
- Done: the programs of every contract in one list, with the folders they lie in.
- Done: programs named `scopewright-NAME` on PATH stand in the same list (DATA-24).
- Done: one dialog that allows a program and one set of grants. What was allowed for exports stays allowed.
- Done: Scopewright allows a program by the person's click in its window alone. None of its commands does, so no agent and no
  script can through Scopewright. A program that runs as the person, such as an agent with a terminal, can change the list's file.
- Done: a program signed by Scopewright needs no click (DATA-23).
- Done: a list that belongs to another user, or that other users could change, allows nothing. It is put aside, and the page
  says so.
- Done: the page says what the list still allows, which kinds of work are new, and why a program can't be allowed.
- Done: the page says how many other versions of an allowed program stay allowed, and takes them back by one button.
- Done: an answer holds only while the list still says what the person was shown, also where another Scopewright changed it.
