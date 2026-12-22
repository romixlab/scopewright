---
id: DEV-4
title: Firmware update
status: planned
summary: Check, restart into the updater, write, back with the new version; several devices one after another.
code:
  - crates/domain/sw_dfu/src
  - crates/ui/sw_devices_ui/src/firmware.rs
tests:
  - crates/ui/sw_devices_ui/tests/it/firmware.rs
---

A Portwright takes no image over its API: it restarts into the bootloader of its chip, and the image goes over USB DFU
from the PC. In a browser the panel shows the version and says that the desktop app does the update.
