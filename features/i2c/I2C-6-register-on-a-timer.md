---
id: I2C-6
title: A register on a timer
status: testing
summary: A register read again and again is a source like an ADC channel, always recorded.
code:
  - crates/domain/sw_i2c/src/watch.rs
  - crates/domain/sw_recording/src/registers.rs
  - crates/domain/sw_recording/src/timers.rs
  - crates/ui/sw_i2c_ui/src/chart.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/watch.rs
  - crates/ui/sw_i2c_ui/tests/it/chart.rs
related: [ADC-1, I2C-3, I2C-4]
agents:
  area: buses
  can: Read a register of an I2C chip on a timer and record its value as a track.
  reach: [session.inputs.watch_register, session.inputs.unwatch]
  words: [poll, sensor, periodically]
---

- `session.inputs.watch_register` starts it and `unwatch` stops it.
- An agent is asked once, at the start. Opening a project starts no timer.
- The register is named by a map of the project, of this PC or of the app. Its file is read off the calling thread.
- A read that comes late is skipped and counted. At most 32 timers run on a bus, each every 10 ms to 1 h.
- A read without an answer leaves a gap. While the bus is off the timer tries once a second.
- The bus's file keeps which registers were read and how often; the tile lists those as stopped.
- The tile charts the last minute; the values stand on a lane of the timeline.
