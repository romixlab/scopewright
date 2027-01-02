---
id: PLAT-35
title: One clock after close
status: done
summary: A session closed after a save went on untitled on the saved project's clock, so the two could not be compared.
code:
  - crates/commands/sw_commands/src/closing.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/compare.rs
agents:
  inside: a fault that is fixed
---

The comparison refused them (`CompareError::SharedClock`).

- Done: the new untitled project gets a clock of its own, mixed from the session's record and how many stores it
  has held (`sw_commands/src/closing.rs`, `fresh`). Tests: `sw_commands_tests/tests/it/compare.rs`.
