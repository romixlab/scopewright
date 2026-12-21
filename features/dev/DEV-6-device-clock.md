---
id: DEV-6
title: Device clock
status: wip
summary: Device time mapped onto the host clock, so tracks of several devices align.
code:
  - crates/domain/sw_devices/src/clock.rs
---

- Done: a recording reads each device's clock once, at its start (`sw_clock`, `sw_devices/src/clock.rs`).
- Missing: the drift of the device's crystal, followed while the recording runs.
