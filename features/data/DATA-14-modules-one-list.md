---
id: DATA-14
title: Modules in one list
status: wip
summary: Module programs of every contract stand in one list, and one dialog of the app allows them.
code:
  - crates/domain/sw_modules/src
  - crates/domain/sw_programs/src
tests:
  - crates/domain/sw_modules/tests/it
related: [FILE-15, DATA-15, DATA-16]
---

A module is an export format, a reader of files or a step on tables, the app's own or a program in a folder.

- Done: the list of the app's own readers and steps, from which each is started (`InUse`).
- Left: the programs of every contract in one list, with the folders they lie in.
- Left: one dialog that allows a program and one set of grants. What was allowed for exports stays allowed.
- Left: only the person at the app's window allows a program. No command, agent or script can.
