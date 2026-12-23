---
id: GPIO-2
title: Edges on the timeline
status: wip
summary: GPIO pin edges are recorded and drawn on the timeline.
code:
  - crates/domain/sw_gpio/src/edges.rs
tests:
  - crates/domain/sw_gpio/src/edges.rs
related: [ADC-1, PLAT-75]
---

The timeline and the inspector tell a recorded edge as text: the pin goes high, goes low, or an event of the device's
own.

Left: the recording that opens a pin's edges.
