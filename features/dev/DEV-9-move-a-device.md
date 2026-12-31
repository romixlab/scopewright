---
id: DEV-9
title: Move a device
status: done
summary: An open device moves from direct to the hub and back from its card, its route shown.
code:
  - crates/domain/sw_recording/src/hub.rs
  - crates/domain/sw_devices/src/ww_hub/device.rs
  - crates/ui/sw_devices_ui/src/list.rs
tests:
  - crates/domain/sw_devices/tests/it/ww_hub.rs
  - crates/tests/sw_commands_tests/tests/it/hub.rs
  - crates/ui/sw_devices_ui/tests/it/list.rs
media:
  - crates/ui/sw_devices_ui/tests/snapshots/devices.png
agents:
  area: devices
  can: Move an open device into the hub, so other programs share it, or back to this app alone.
  reach: [hub.move_to]
  words: [share, route, exclusive]
---

A refused move shows its error, naming the programs that use the device. Only a move into the hub starts a hub.

- `hub.move_to` with `MoveError` (`sw_devices_api`), `HubArea::move_to` (`sw_recording/src/hub.rs`), wire_weaver's
  `move_to_hub` and `move_to_direct` (`sw_devices/src/ww_hub/device.rs`). A USB device opens directly, the hub
  taking it only on a move: by its serial number, or by its port when it has none (`usb_key`, `usb_direct`).
- The Move button: `sw_devices_ui/src/list.rs`. Tests: `sw_devices/tests/it/ww_hub.rs`, `sw_commands_tests/tests/it/hub.rs`,
  `sw_devices_ui/tests/it/list.rs`, snapshot `devices.png`.
