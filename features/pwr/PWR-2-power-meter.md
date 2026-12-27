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
- The lanes show the live values (REC-25): they go on over a new observation and a restart of the dongle, with a gap.
- A chart is empty where nothing was measured yet. Back flow is under the line at zero.
- The line under the current always says who feeds whom, so it moves nothing; under 10 mA it is noise.

Left: the readings as tracks of the timeline.
