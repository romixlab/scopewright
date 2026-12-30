---
id: CAN-9
title: Bus errors and gaps
status: wip
summary: Errors of a bus, its state and frames that were lost show on the timeline as such, never as silence.
code:
  - crates/domain/sw_can/src/health.rs
related: [CAN-2, CAN-6]
---

- Lost frames are a gap of the frame track, and the signals decoded from it are unknown until their next value.
- An error of the `bus_errors` stream is told with its kind and whether the controller was sending.
- Missing: the state of the bus on a lane, and both in the panel.
