---
id: DEV-8
title: Devices without a hub
status: done
summary: The list shows every device reachable, through the hub while it runs and directly on USB, the LAN and in this process, live.
code:
  - crates/domain/sw_devices/src/ww_hub/mod.rs
  - crates/domain/sw_recording/src/hub.rs
  - crates/ui/sw_devices_ui/src/sources.rs
tests:
  - crates/domain/sw_devices/tests/it/ww_hub.rs
  - crates/tests/sw_commands_tests/tests/it/hub.rs
  - crates/ui/sw_devices_ui/tests/it/hub.rs
related: [DEV-16]
agents:
  inside: how devices are reached, told by DEV-1
---

A line above the list names where it looks; RTT is off there with its reason (DEV-16).

- wire_weaver's `DeviceList` and its watch (`sw_devices/src/ww_hub/mod.rs`, `list.rs`); a device reached only
  directly opens directly (`device.rs`). `hub.sources` tells where (`sw_devices_api`, `sw_recording/src/hub.rs`).
- The sources line: `sw_devices_ui/src/sources.rs`.
- Tests: `sw_devices/tests/it/ww_hub.rs`, `sw_commands_tests/tests/it/hub.rs`, `sw_devices_ui/tests/it/hub.rs`.
