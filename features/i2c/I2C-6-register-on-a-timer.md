---
id: I2C-6
title: A register on a timer
status: planned
summary: A register read again and again is a source like an ADC channel, always recorded.
code:
  - crates/domain/sw_recording/src/registers.rs
related: [ADC-1, I2C-3, I2C-4]
---

- `session.inputs.watch_register` starts it and `unwatch` stops it. Both are in the API with their effects and limits, and
  answer that they are not built yet.
- An agent is asked once, at the start. Opening a project starts no timer.
- A read that comes late is skipped and counted. At most 32 timers run on a bus, each every 10 ms to 1 h.
- The tile charts the last minute; the values stand on a lane of the timeline.
