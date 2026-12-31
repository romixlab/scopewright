---
id: DEV-2
title: Device info
status: wip
summary: Firmware, board, last reset, label and counters of a device.
code:
  - crates/domain/sw_portwright/src/info.rs
  - crates/ui/sw_portwright_ui/src/info.rs
tests:
  - crates/ui/sw_portwright_ui/tests/it/info.rs
media:
  - crates/ui/sw_portwright_ui/tests/snapshots/info.png
related: [LOG-1, PLAT-75]
agents:
  area: devices
  can: Show a Portwright's board, firmware and last reset, and keep a name and notes in it.
  reach: [layouts.open_widget#portwright-info, hub.connect]
  lacks: It does not show the values of the counters.
  words: [crash, serial number, info]
---

The Device panel shows the board with a small picture, its contacts lit by what they carry, the firmware, the last reset
with what is left of a crash, and the counters' memory. It keeps a name and notes in the dongle, and copies the serial
number.

- The picture and the fields grow with the tile. The serial number stands in full where it fits, and notes take as many
  lines as they need. The bars, charts and dips of the other Portwright panels have the rest of their row, and the board of the Pins
  panel has the width of its tile.

Left: the values of the counters, which need the names from the firmware's file, and clearing the crash record.
