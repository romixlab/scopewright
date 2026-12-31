---
id: DEV-4
title: Firmware update
status: wip
summary: Check, restart into the updater, write, back with the new version; several devices one after another.
code:
  - crates/contracts/sw_firmware_api/src
  - crates/domain/sw_recording/src/firmware.rs
  - crates/domain/sw_dfu/src
  - crates/domain/sw_portwright/src/driving.rs
  - crates/domain/sw_portwright_update/src
  - crates/domain/sw_recording/src/hub/aside.rs
  - crates/ui/sw_devices_ui/src/firmware.rs
  - crates/ui/sw_devices_ui/src/firmware
  - crates/ui/sw_device_panels/src/firmware.rs
tests:
  - crates/domain/sw_dfu/src
  - crates/domain/sw_portwright_update/tests/it
  - crates/tests/sw_commands_tests/tests/it/firmware.rs
  - crates/ui/sw_devices_ui/tests/it/firmware.rs
  - crates/ui/sw_portwright_ui/tests/it/farm/updates.rs
related: [DEV-34, DEV-35]
agents:
  area: devices
  can: Look up the latest firmware of a Portwright and write it to one or several, one after another.
  reach: [firmware.status, firmware.check, firmware.uses, firmware.update, layouts.open_widget#device-firmware]
  lacks: It updates no other device and takes no image from a file.
  words: [flash, DFU, bootloader, upgrade]
---

A Portwright takes no image over its API: it restarts into the bootloader of its chip, and the image goes over USB DFU
from the PC. The update code is Portwright's own crate, `portwright-core`: it fetches the latest release, checks its
signature, its version and the board, writes the image and reads it back. An older or foreign image is refused there,
and Scopewright adds no way around it. In a browser the panel shows the version and says that the desktop app does the
update.

The update belongs to the session, not to the panel: it goes on when the panel closes. Its commands are `firmware`:

- `status`: the latest release and how far each device of the last update is.
- `check` looks the latest release up.
- `uses`: what a device records and drives now (plug and header VBUS, the relay, the USB PD source, GPIO outputs).
- `update` writes the latest release to one or more devices, one after another. The first failure stops the rest. The
  device leaves the session meanwhile, nothing else opens it, and it is connected again afterwards.

Every update asks first (DEV-34) and says what it ends on a device in use. An agent's update asks the person each time;
that yes is never kept. A device in use is refused unless the call says `anyway`.

A failure says why, what is in the flash and what gets the dongle back, at each step. After a write that broke the
dongle waits in its bootloader, and "Try again" finishes the update from there.

Not there yet:

- A dongle found in its bootloader after the app started again: the session no longer knows whose it is.
- A dongle on an older wire line, which answers no call of this app: the updater has to restart it.
- A board without a page of its own in the bootloader needs Portwright's own program once.
- Releases before 0.41.0 have no image this update takes; the panel then says that it could not check.
- The day and the notes of a release.
- Between two devices of one update only recording is checked again, not what the next one drives.
