---
id: PLAT-39
title: RAM limit mode
status: done
summary: "`session.memory_full` says what a session in RAM does at `session.memory_max`: stop the recording (the default), or drop the oldest data and go on."
code:
  - crates/domain/sw_session_host/src/fill.rs
  - crates/commands/sw_commands/src/memory.rs
  - crates/ui/sw_session_ui/src/keep/ram.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/memory.rs
  - crates/product/scopewright/tests/it/keep.rs
agents:
  area: project
  can: Tell how full the memory of a project is, and move its data to disk while it records.
  reach: [session.project.storage, session.project.spill]
  lacks: Whether a recording stops or drops its oldest data at the limit is a setting of the person.
  words: [RAM, limit, spill]
---

Dropped stretches read as evicted holes and stay holes in a spill and a save; a spilled session keeps every piece. A
forecast from the fill rate of the last half minute of a recording tells when the limit is due, once within
`session.memory_warn` (default 300 s, 0 for never).

- Done: the store drops through eventfull's dropping `MemoryBound` (`sw_capture`, `Captures::kept`); the keeper
  samples the fill and forecasts (`sw_session_host/src/fill.rs`, `sw_commands/src/memory.rs`). `session.current` tells
  `at_limit`, `dropped` and `full_in`; contract version 34. The log has `session.memory_dropping`.
- Done: the bottom bar's readout shows how full the limit is ("RAM 45%"). An item on the bar's left says what
  happens at the limit, when it is due, or how much was dropped; its popover offers Save as and Spill to disk. A
  notice tells the forecast and the first drop (`sw_session_ui/src/keep/ram.rs`).
- Tests: `sw_commands_tests/tests/it/memory.rs` (both modes at the limit, a spill and save after drops, the forecast,
  defaults off), `fill.rs`, `ram.rs`, `scopewright/tests/it/keep.rs`.
