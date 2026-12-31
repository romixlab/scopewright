---
id: REC-15
title: Level of ADCs, power channels and buses
status: done
summary: "The streams of a device give a level without a recording: a value with its unit, or items a second for a bus."
code:
  - crates/domain/sw_devices/src/readings/stream.rs
tests:
  - crates/domain/sw_devices/tests/it/stream_readings.rs
related: [REC-2, REC-16, ADC-1]
agents:
  inside: which sources give a level; REC-16 tells how to read it
---

- A stream is opened once for all who read it, and closed after the last one leaves.
- A recording that runs feeds the readings, so the device streams once.
- A reading tells the lowest, highest and average value since the one before it.
