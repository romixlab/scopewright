---
id: CAN-9
title: Bus errors and gaps
status: wip
summary: Errors of a bus, its state and frames that were lost show on the timeline as such, never as silence.
code:
  - crates/domain/sw_can/src/health.rs
  - crates/tests/sw_fake_can_bus/src/can_bus.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/can_health.rs
related: [CAN-2, CAN-6]
agents:
  area: can
  can: Show lost frames as a gap, and a bus's errors and state as lanes where the device offers them.
  reach: [capture.record]
  words: [bus off, passive, warning, counter]
---

- Lost frames are a gap of the frame track, and the signals decoded from it are unknown until their next value.
- An error of the `bus_errors` stream is told with its kind and whether the controller was sending.
- The state of a bus (active, warning, passive, bus off, stopped, sleeping) is a lane whose value holds until it changes,
  with both error counters. A device must offer `status` to observers for it; `sw_can::health::told` gives the reason for
  one that does not.
- A device that was away leaves a gap in the frames up to the first that comes again, and its state unknown meanwhile.
- Missing: errors in the panel; a mark after the last frame when a recording stops while its device is away.
