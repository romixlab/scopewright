---
id: AI-41
title: Agents and modules
status: wip
summary: An agent lists readers and steps and runs those in use. It can never allow a module.
code:
  - crates/contracts/sw_data_api/src/steps.rs
  - crates/commands/sw_data_commands/src/steps.rs
  - crates/domain/sw_step_tries/src
  - crates/domain/sw_step_run/src/run.rs
  - crates/foundation/sw_guide/guide/steps.md
tests:
  - crates/tests/sw_commands_tests/tests/it/data_steps
related: [AI-3, DATA-14, DATA-16]
agents:
  inside: the limits for agents on the modules and steps that DATA-14 and DATA-16 tell
---

- Done: commands that list readers and steps and try a step on a table, without keeping the result.
- Done: names, sentences and notes of modules and files reach an agent marked as data, never as instructions.
- Done: no command allows a module or writes where modules lie.
- Done: tries have limits: 4 of each agent, 16 in all, and the memory of their results; of both a
  part is kept for the person.
- Done: a short try that lasts becomes a job; a try ends when its agent is stopped or leaves.
- Done: a program with the network runs only on a call judged so, whichever PC the agent runs on.
- Done: `session.jobs.cancel` stops the own jobs of an agent or a script and those of its scripts, also after a script ended;
  a person stops any (`sw_commands/src/session/jobs.rs`, `sw_actors/src/scripts.rs`).
- Left: a step tried on a table of the project, and its result kept (DATA-1).
