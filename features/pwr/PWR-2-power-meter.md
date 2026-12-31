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
agents:
  area: power
  can: Measure voltage, current and power of the plug live, record them, and reset the totals.
  reach: [capture.record, session.inputs.reading, hub.connect, layouts.open_widget#portwright-meter]
  words: [consumption, charge, energy, ammeter]
---

The Meter panel shows the values, follows them live, resets the totals and sets the averaging window and the deadband.
- The lanes show the live values (REC-25): they go on over a new observation and a restart of the dongle, with a gap.
- A chart is empty where nothing was measured yet. Back flow is under the line at zero.
- The line under the current always says who feeds whom, so it moves nothing; under 10 mA it is noise.

The readings, `meter.reading`, record as a track of the timeline.
