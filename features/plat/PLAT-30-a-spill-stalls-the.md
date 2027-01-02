---
id: PLAT-30
title: A spill stalls the window
status: done
summary: A spill to the untitled folder held the project's lock while writing, so the window's frames stopped until the spill ended.
code:
  - crates/commands/sw_commands/src/spilling.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/spilling.rs
  - crates/product/scopewright/tests/it/keep.rs
agents:
  inside: a fault that is fixed
---

A spill to the untitled folder wrote the store with the project's lock held, and the window's read of the session
(`session.current`) waited on that lock, so frames stopped until the spill ended.

- Done: the spill copies on a task of its own and takes the project's lock only to pick its folder and to settle
  there (`sw_commands/src/spilling.rs`). Tests: `sw_commands_tests/tests/it/spilling.rs`, `scopewright/tests/it/keep.rs`.
