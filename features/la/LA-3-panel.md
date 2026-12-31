---
id: LA-3
title: Logic analyzer panel
status: wip
summary: Channels, rate, depth, trigger and Capture in one panel, with the state of the capture.
code:
  - crates/ui/sw_logic_ui/src
tests:
  - crates/ui/sw_logic_ui/tests/it
related: [LA-1, LA-2, LA-4]
agents:
  inside: the panel for the captures and streams that LA-1 and LA-2 tell
---

- The device view opens it on an analyzer. Channels show by the names the device gives, each with a tick and a condition
  of the trigger: low, high, rises, falls, any edge. Unticked channels keep their condition, and it is not used.
- The rates offered fit the number of channels chosen; the depth tells how long it lasts, as do the samples before the
  trigger. The threshold can be set where a ticked channel has one.
- Capture, Stream and Cancel, and what the analyzer does now with the progress of the readout.
- A choice a device lacks is off, with the reason. What the analyzer would refuse shows at its field, and nothing is sent.
- The settings are kept with the tab. A capture goes on when the tab is closed.
- Missing: Stream is off while the session answers that this version does not stream (LA-2). A panel opened anew does not
  follow a capture that already runs. Names of the person's own for the channels (LA-4).
