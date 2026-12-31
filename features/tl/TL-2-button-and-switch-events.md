---
id: TL-2
title: Button and switch events
status: wip
summary: Button and switch events of a device on the timeline; a panel with the button, switch, USB hub and SWD.
code:
  - crates/domain/sw_portwright/src/inputs.rs
  - crates/domain/sw_portwright/src/inputs/describe.rs
  - crates/ui/sw_portwright_ui/src/inputs.rs
tests:
  - crates/ui/sw_portwright_ui/tests/it/inputs.rs
related: [PLAT-75]
agents:
  area: devices
  can: Show a dongle's button, switch, USB hub and SWD session in a panel.
  reach: [layouts.open_widget#portwright-inputs]
  words: [button, switch, hub reset]
---

The Inputs panel shows the button, the switch, the USB hub and the SWD session, sets what a press does and resets the
hub. Button and switch events, hub states and SWD sessions are told in words on the timeline.
Left: pictures of the button and the switch.
