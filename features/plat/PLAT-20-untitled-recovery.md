---
id: PLAT-20
title: Untitled recovery
status: done
summary: A spilled untitled project stays in `untitled/` after a quit or a crash.
code:
  - crates/commands/sw_commands/src/recovery.rs
  - crates/commands/sw_commands/src/process.rs
  - crates/commands/sw_commands/src/opening.rs
  - crates/ui/sw_session_ui/src/recover
tests:
  - crates/tests/sw_commands_tests/tests/it/recover.rs
  - crates/product/scopewright/tests/it/recover.rs
related: [PLAT-67]
agents:
  area: project
  can: Find and reopen unsaved projects that an earlier quit or crash left, or discard them.
  reach: [session.untitled, session.open, session.discard_untitled]
  words: [recover, autosave, lost]
---

At start, `recovery::scan` removes those without tapes or user items and those left `session.untitled_keep_days` or more
(14 by default), each logged, and keeps the rest as `Recoverable`s on the process (`sw_commands/src/recovery.rs`,
`lib.rs`, `process.rs`).

- `session.untitled` lists them; `session.open` opens one back, still untitled (PLAT-67), and drops it from the
  list; `session.discard_untitled` removes one unopened (`sw_commands/src/session.rs`, `opening.rs`).
- The bottom bar's `session.untitled` item names how many; a click opens a popover listing each with its name,
  size and age, Open and Discard (`sw_session_ui/src/recover`).
- Tests: `sw_commands/src/recovery.rs` (empty, old, not-a-project), `sw_commands_tests/tests/it/recover.rs`,
  `scopewright/tests/it/recover.rs` (kittest: opens one back from the bar).
