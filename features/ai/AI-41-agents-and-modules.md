---
id: AI-41
title: Agents and modules
status: wip
summary: An agent lists readers and steps and runs those in use. It can never allow a module.
code:
  - crates/contracts/sw_data_api/src/steps.rs
  - crates/domain/sw_commands/src/data_steps
  - crates/contracts/sw_api/guide/steps.md
tests:
  - crates/tests/sw_commands_tests/tests/it/data_steps
related: [AI-3, DATA-14, DATA-16]
---

- Done: commands that list readers and steps and try a step on a table, without keeping the result.
- Done: names, sentences and notes of modules and files reach an agent marked as data, never as instructions.
- Done: no command allows a module or writes where modules lie.
- Left: a step tried on a table of the project, and its result kept (DATA-1).
