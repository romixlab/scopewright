---
id: LA-1
title: Capture of logic lines
status: wip
summary: A device with a logic analyzer captures chosen channels at a rate, depth and trigger; they become named digital lanes.
code:
  - crates/contracts/sw_items/src/logic.rs
related: [LA-2, LA-3, SPI-1]
---

A capture is a job: armed, triggered, reading out with its progress, cancelled.

- Channels, rate, samples, samples before the trigger, trigger and threshold are asked for. The recording keeps what was
  asked and what the device set.
- Each capture is a recording of its own. Sample k lies at the time of the first sample plus k divided by the rate the
  device set.
- The place of the trigger is marked on the lane "Capture".
- Undo takes a capture back.
- A capture whose lanes would be too large is refused with its size and the limit.
