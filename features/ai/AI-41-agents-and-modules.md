---
id: AI-41
title: Agents and modules
status: wip
summary: An agent lists readers and steps and runs those in use. It can never allow a module.
code:
  - crates/contracts/sw_data_api/src
tests:
  - crates/domain/sw_commands_tests/tests/it
related: [AI-3, DATA-14, DATA-16]
---

- Left: commands that list readers and steps and try a step on a table, without keeping the result.
- Left: names, sentences and notes of modules and files reach an agent marked as data, never as instructions.
- Left: no command allows a module or writes where modules lie.
