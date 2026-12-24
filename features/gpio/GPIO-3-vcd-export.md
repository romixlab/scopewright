---
id: GPIO-3
title: Export levels as VCD
status: planned
summary: The levels of pins are written as a VCD file, which GTKWave and other logic viewers open.
code:
  - crates/domain/sw_export/src/levels.rs
tests:
  - crates/domain/sw_export/tests/it/levels.rs
related: [GPIO-2, FILE-15]
---

- Done: the changes of up to 64 pins are read merged by time, for a dump or a table; a level nobody recorded is said to
  be so (`sw_export/src/levels.rs`).
- Left: the file itself, in `eventfull_export_vcd`.
