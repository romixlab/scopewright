---
id: DEV-6
title: Device clock
status: done
summary: Device time mapped onto the host clock, so tracks of several devices align.
code:
  - crates/domain/sw_clock
  - crates/domain/sw_devices/src/clock.rs
  - crates/domain/sw_session_host/src/device_clock.rs
related: [REC-26]
agents:
  inside: how recordings of several devices line up in time
---

- A recording reads each device's clock at its start, then every 10 s while a stream of the device is recorded: the
  drift of the device's crystal is taken out of the times of its items.
- When the device comes back, its clock is read anew before its streams open. One that does not answer is recorded at
  arrival times.
- The clock knows how far it may be off: half the way of its last reading, and what the drift then moved it by. The delay
  of live data shows it (REC-26).
