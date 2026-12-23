# sw_dfu

Firmware update: what a device says of its firmware, the steps of an update and what each left behind.

Layer `domain` (DEV-4).

- `node`: what a device says of its firmware.
- `updater`: `FirmwareUpdater`, what a kind of device needs for an update, and a `Release`. The crate that has an
  updater submits it as `Linked`; the app links none yet.
- `run`: check, restart, write, back, for one device and for several. The first failure stops the rest.
- `failure`: the step that failed, why, and what is in the flash.
