---
id: CAN-3
title: Export a CAN log
status: planned
summary: CAN tracks are written as a log other CAN programs open and replay, as candump, ASC or pcapng.
code:
  - crates/domain/sw_export/src/frames.rs
tests:
  - crates/domain/sw_export/tests/it/frames.rs
related: [CAN-2, FILE-15]
---

- Done: the frames of several buses are read merged by time, for a log or a table (`sw_export/src/frames.rs`).
- Left: the three formats, in `eventfull_export_can`.
