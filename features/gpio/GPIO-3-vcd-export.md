---
id: GPIO-3
title: Export levels as VCD
status: done
summary: The levels of pins are written as a VCD file, which GTKWave and other logic viewers open.
code:
  - crates/domain/sw_export/src/levels.rs
  - crates/domain/sw_export/src/levels/bank.rs
tests:
  - crates/domain/sw_export/tests/it/levels.rs
related: [GPIO-2, FILE-15]
agents:
  area: buses
  can: Write the recorded levels of up to 64 pins as a VCD file.
  reach: [session.exports.start]
  words: [GTKWave, waveform, logic viewer]
---

- Done: the changes of up to 64 pins are read merged by time, for a dump or a table; a level nobody recorded is said to
  be so (`sw_export/src/levels.rs`).
- Done: the file itself, in `eventfull_export_vcd`.
- Done: a bank of signals exports as levels, a line for each wire, and as items with the value of each signal. A bank has no
  samples to export. A line without a name is called by its channel.
