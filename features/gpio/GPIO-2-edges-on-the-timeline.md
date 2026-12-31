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
agents:
  area: buses
  can: Record the rising and falling edges of a GPIO pin as events on the timeline.
  reach: [capture.record, session.sources.list]
  lacks: A recording of every source leaves the pins out, so name them.
  words: [interrupt, level change]
---

The timeline and the inspector tell a recorded edge as text: the pin goes high, goes low, or an event of the device's
own.

A recording that names a pin as a source opens its rising and falling edges (ADC-1).
