---
id: DEV-4
title: Firmware update
status: partial
summary: Check, restart into the updater, write, back with the new version; several devices one after another.
code:
  - crates/domain/sw_dfu/src
  - crates/ui/sw_devices_ui/src/firmware.rs
  - crates/ui/sw_devices_ui/src/firmware
tests:
  - crates/domain/sw_dfu/src
  - crates/ui/sw_devices_ui/tests/it/firmware.rs
---

A Portwright takes no image over its API: it restarts into the bootloader of its chip, and the image goes over USB DFU
from the PC. In a browser the panel shows the version and says that the desktop app does the update.

The panel shows the version that runs and the latest release, and takes the device through the four steps. The restart
asks first (DEV-34); a no ends the update with nothing written. A failure says what is in the flash. After a write that
broke the dongle waits in its bootloader, and "Try again" finishes the update without a restart. The updater is an
interface, `FirmwareUpdater`, that a crate submits.

Not there yet:

- The real updater, without which the button is off with the reason.
- One button for several devices (`update_all` runs them one after another).
- A dongle found in its bootloader by a panel that opens later: the updater has to list them.
- A dongle on an older wire line, which answers no call of this app: the updater has to restart it.
