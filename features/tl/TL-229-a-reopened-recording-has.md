---
id: TL-229
title: A reopened recording has no lane
status: done
summary: A project saved with a recording and opened again drew no lane for it.
code:
  - crates/domain/sw_capture/src/shown.rs
  - crates/domain/sw_session/src/record.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/record.rs
related: [TL-261]
agents:
  inside: a bug in what a project shows when opened again
---

The timeline gives a lane to the tracks of a put and of a run being written. A recording closed without a put, while an
opened sound file's run kept its put (`sw_capture/src/shown.rs`).

Each stretch of a recording that ends is put on show now (`show_ended` in `sw_session/src/record.rs`, TL-261),
and a save keeps the put.
