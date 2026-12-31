---
id: DEV-18
title: Discover the LAN on demand
status: done
summary: On Windows the app opens no network socket at start, so the firewall does not ask then.
code:
  - crates/domain/sw_recording/src/hub.rs
  - crates/domain/sw_devices/src/ww_hub/mod.rs
  - crates/product/scopewright/src/session.rs
  - crates/ui/sw_devices_ui/src/sources.rs
tests:
  - crates/domain/sw_devices/tests/it/ww_hub.rs
  - crates/tests/sw_commands_tests/tests/it/hub.rs
  - crates/tests/sw_commands_tests/tests/it/ww_hub.rs
  - crates/ui/sw_devices_ui/tests/it/hub.rs
agents:
  area: devices
  can: Tell where devices are looked for, and start the search of the local network.
  reach: [hub.sources, hub.discover]
  words: [LAN, WiFi, mDNS, firewall]
---

Discover on the Devices panel's sources line starts the search of the local network (mDNS, UDP port 5353), and the
firewall asks with it. Elsewhere the search starts with the app; Discover retries one that failed.

- `hub.discover` and `DeviceSources.discover` (`sw_devices_api`, `sw_recording/src/hub.rs`). `LanStart` picks when
  the search starts; the port then watches a device list with the LAN (`sw_devices/src/ww_hub/mod.rs`). Windows
  takes `LanStart::OnDiscover` in `Session::find_devices` (`scopewright/src/session.rs`).
- The button: `sw_devices_ui/src/sources.rs`. Tests: `sw_devices/tests/it/ww_hub.rs`, `sw_commands_tests/tests/it/hub.rs`,
  `sw_commands_tests/tests/it/ww_hub.rs`, `sw_devices_ui/tests/it/hub.rs`.
