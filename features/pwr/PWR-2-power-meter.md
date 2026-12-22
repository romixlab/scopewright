---
id: PWR-2
title: Power meter
status: wip
summary: Voltage, current and power as live tracks; totals with reset; window and deadband.
code:
  - crates/domain/sw_portwright/src/meter.rs
  - crates/ui/sw_portwright_ui/src/meter.rs
tests:
  - crates/ui/sw_portwright_ui/tests/it/meter.rs
media:
  - crates/ui/sw_portwright_ui/tests/snapshots/meter.png
related: [PLAT-75]
---

The Meter panel shows the values, follows them live, resets the totals and sets the averaging window and the deadband.
Left: a lane that shows back flow below its zero line, and the readings as tracks of the timeline.
