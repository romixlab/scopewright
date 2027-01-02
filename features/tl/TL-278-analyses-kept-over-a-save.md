---
id: TL-278
title: Analyses kept over a save and a reopen
status: done
summary: A Save As takes the computed analyses along, and a project closed and opened again in the same app draws and computes them.
code:
  - crates/domain/sw_jobs/src/analysis/keep.rs
  - crates/domain/sw_jobs/src/analysis/leave.rs
  - crates/commands/sw_commands/src/saving.rs
  - crates/commands/sw_commands/src/joining.rs
  - crates/commands/sw_commands/src/state.rs
  - crates/ui/sw_timeline_ui/src/analyse.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/leaving.rs
  - crates/ui/sw_timeline_ui/tests/it/spectrogram.rs
related: [TL-230]
agents:
  inside: results stay over a save, as anyone expects
---

A bug, fixed: Save As of a project on disk, and the first save of one kept as a folder of pieces, computed every
unsaved analysis again. A project with an analysis, closed and opened again in the same app, opened read-only: its
spectrogram was not drawn, and a new one was refused.

- Cause: the new store took no unsaved run of the old one. The list of results held the old store, and so its file's
  lock, after the close.
- Done: the new store takes the finished unsaved results along by eventfull's CORE-201 (`sw_jobs/src/analysis/keep.rs`,
  `adopt_unsaved`; `sw_commands/src/saving.rs`, `joining.rs`).
- Done: a session that leaves a store asks its analysis jobs to stop and closes it (`sw_commands/src/state.rs`,
  `leave`; `sw_jobs/src/analysis/leave.rs`). A result still computed then is computed again from its recipe.
- Done: a menu choice that starts nothing says so in the panel's status (`sw_timeline_ui/src/analyse.rs`).
- Tests: `sw_commands_tests/tests/it/leaving.rs`, `sw_timeline_ui/tests/it/spectrogram.rs`.
