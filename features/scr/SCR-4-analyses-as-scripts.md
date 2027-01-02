---
id: SCR-4
title: Analyses as scripts
status: wip
summary: An analysis written in Rhai stands in the Analyse menu beside the built-in ones and writes tracks like them.
code:
  - crates/domain/sw_script_rhai/src/analyse.rs
  - crates/domain/sw_jobs/src/scripted.rs
  - crates/domain/sw_jobs/src/script.rs
  - crates/domain/sw_jobs/src/scripted/tries.rs
  - crates/commands/sw_commands/src/session/analyses.rs
  - crates/ui/sw_timeline_ui/src/scripted.rs
tests:
  - crates/domain/sw_script_rhai/tests/it/analyses.rs
  - crates/tests/sw_commands_tests/tests/it/scripted.rs
related: [SCR-1, DEC-6, TL-330]
agents:
  area: scripts
  can: Write an analysis as a script and run it on a track or a span.
  reach: [scripts.create, session.analyses.start#Script, session.analyses.start_span#Script]
  words: [custom analysis, Rhai]
---

It reads its input and writes its result, and has no commands.

- It runs again when its input grows, its settings change or its text changes. That counts as started by who added it
  to the project. A part that was stopped begins again only by the person, or when its text changes.
- What it reads of its input counts as steps of the script.
- After opening someone else's project it waits for a first Run.

- A lane's menu offers the analyses of the project. `session.analyses` starts one, over a whole track or a span.

Missing: the menu of a selected span does not offer scripts yet.
