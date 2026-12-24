---
id: CAN-3
title: Export a CAN log
status: planned
summary: CAN tracks are written as a log other CAN programs open and replay, as candump, ASC or pcapng.
code:
  - crates/domain/sw_can/src/log
  - crates/domain/sw_export/src/lanes.rs
tests:
  - crates/domain/sw_can/tests/it/frames.rs
  - crates/domain/sw_can/tests/it/log.rs
  - crates/domain/sw_export/tests/it/lanes.rs
related: [CAN-2, FILE-15]
---

- Done: the frames of several buses are read merged by time, for a log format to write (`sw_can/src/log/mod.rs`).
- Left: the three formats.
