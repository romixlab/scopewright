---
id: DEV-3
title: Device settings
status: wip
summary: Read, edit and reset the settings a device keeps over a power cycle.
code:
  - crates/domain/sw_portwright/src/settings.rs
  - crates/ui/sw_portwright_ui/src/settings.rs
tests:
  - crates/ui/sw_portwright_ui/tests/it/settings.rs
media:
  - crates/ui/sw_portwright_ui/tests/snapshots/settings.png
related: [PLAT-75]
agents:
  area: devices
  can: Show and set what a Portwright does at power-on, its button, its plug's UART and its VBUS limits.
  reach: [layouts.open_widget#portwright-settings, hub.connect]
  lacks: No other device has such a panel.
  words: [configuration, defaults]
---

The Settings panel shows and sets what the dongle does at power-on, its button, the plug's UART and the limits of plug
VBUS. It keeps the Meter's values. Defaults puts everything back, the dongle's name and notes too, and asks first (DEV-34).
While it is shown it reads the dongle every 2 s, so a change made elsewhere shows.
Left: the settings of other devices.
