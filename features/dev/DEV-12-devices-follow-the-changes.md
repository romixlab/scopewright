---
id: DEV-12
title: Devices follow the changes
status: done
summary: The Devices panel reads the devices again on each change of devices or roles, such as a device plugged in or out.
code:
  - crates/domain/sw_devices/src/port.rs
  - crates/domain/sw_devices/src/ww_hub/mod.rs
  - crates/domain/sw_recording/src/hub.rs
  - crates/ui/sw_devices_ui/src/lib.rs
tests:
  - crates/domain/sw_devices/tests/it/ww_hub.rs
  - crates/tests/sw_commands_tests/tests/it/changes.rs
  - crates/ui/sw_devices_ui/tests/it/hub.rs
  - crates/product/scopewright/tests/it/devices.rs
agents:
  inside: how the list of devices stays up to date
---

The Devices panel reads the devices again when `session.history.changes` tells of a change of the devices or roles: a
device plugged in or out, the hub gone or back.

- The port tells its followers each listing, with where it looked, and `None` while the devices cannot be read
  (`sw_devices/src/port.rs`, `ww_hub/mod.rs`); the session notes either as a change of the devices
  (`sw_recording/src/hub.rs`). The panel: `sw_devices_ui/src/lib.rs`.
- Tests: `sw_devices/tests/it/ww_hub.rs`, `sw_commands_tests/tests/it/changes.rs`, `sw_devices_ui/tests/it/hub.rs`,
  `scopewright/tests/it/devices.rs`.
