---
id: SCR-4
title: Analyses as scripts
status: wip
summary: An analysis written in Rhai stands in the Analyse menu beside the built-in ones and writes tracks like them.
code:
  - crates/domain/sw_script_rhai/src/analyse.rs
tests:
  - crates/domain/sw_script_rhai/tests/it/analyses.rs
related: [SCR-1, DEC-6, TL-330]
---

It reads its input and writes its result, and has no commands.

- It runs again when its input grows, its settings change or its text changes. That counts as started by who added it
  to the project.
- After opening someone else's project it waits for a first Run.

Works: a script reads a series and makes tracks. Missing: the kind in the Analyse menu, and the wait for a first Run.
