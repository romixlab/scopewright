---
id: GPIO-3
title: Export levels as VCD
status: planned
summary: The levels of pins are written as a VCD file, which GTKWave and other logic viewers open.
code:
  - crates/domain/sw_gpio/src/levels
  - crates/domain/sw_export/src/lanes.rs
tests:
  - crates/domain/sw_gpio/tests/it/levels.rs
  - crates/domain/sw_gpio/tests/it/vcd.rs
  - crates/domain/sw_export/tests/it/lanes.rs
related: [GPIO-2, FILE-15]
---

- Done: the changes of up to 64 pins are read merged by time; a level nobody recorded is unknown
  (`sw_gpio/src/levels/mod.rs`).
- Left: the file itself.
