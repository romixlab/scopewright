---
id: PLAT-25
title: Save as while recording, from disk
status: planned
summary: "`session.project.save_as` of a project opened from a file closes its runs, so it is refused while a recording runs."
code:
  - crates/commands/sw_commands/src/saving.rs
---

It waits for eventfull to transfer a project with open runs (CORE-182; `sw_commands/src/saving.rs`).
