---
id: DEV-11
title: Remove a role
status: done
summary: A command and a button that take a role out of the session.
code:
  - crates/ui/sw_devices_ui/src/roles.rs
tests:
  - crates/domain/sw_devices/tests/it/main.rs
  - crates/tests/sw_commands_tests/tests/it/hub.rs
  - crates/ui/sw_devices_ui/tests/it/list.rs
agents:
  area: devices
  can: Take a role out of the project.
  reach: [hub.remove]
  words: [forget, delete device]
---

A role a person gave stays without a device when the device gets another name, until removed.

- `hub.remove` (`sw_devices_api`, `Roles::remove` in `sw_devices`, `HubArea::remove` in `sw_commands`).
- The Remove button in "Roles without a device" (`sw_devices_ui/src/roles.rs`). Tests: `sw_devices/tests/it/main.rs`,
  `sw_commands_tests/tests/it/hub.rs`, `sw_devices_ui/tests/it/list.rs`.
