# sw_dfu

Firmware update: what a device says of its firmware, the steps of an update and what each left behind, the updates of a
session.

Layer `domain` (DEV-4).

- `node`: what a device says of its firmware.
- `updater`: `FirmwareUpdater`, what updates a kind of device, and a `Release`. The app gives the session one;
  `sw_portwright_update` has the Portwright's.
- `run`: check, restart, write, back for one device.
- `desk`: the latest release and the devices a session updates, one after another. The first failure stops the rest.
- `failure`: the step that failed, why, what is in the flash and what gets the device back.
- `fake`: with the feature `test-support`, an updater in memory for tests.
- `told`: all that as the `firmware` commands tell it, and read back for a panel.
