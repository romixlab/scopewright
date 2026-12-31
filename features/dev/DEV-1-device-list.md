---
id: DEV-1
title: Device list
status: done
summary: The device list shows devices found through the WireWeaver hub and directly, with role, serial, firmware and state, and connects or identifies them.
code:
  - crates/domain/sw_recording/src/hub.rs
  - crates/domain/sw_devices/src/ww_hub
  - crates/domain/sw_devices/src/roles.rs
tests:
  - crates/ui/sw_devices_ui/tests/it/connect.rs
  - crates/ui/sw_devices_ui/tests/it/list.rs
  - crates/product/scopewright/tests/it/devices.rs
related: [DEV-8, DEV-12]
agents:
  area: devices
  can: List the devices found, connect or disconnect one, name its role, pin it, and blink it on the bench.
  reach: [hub.devices, hub.roles, hub.connect, hub.disconnect, hub.bind, hub.pin, hub.label, hub.identify]
  words: [USB, dongle, serial number, LED]
---

Devices found through the WireWeaver hub and directly (DEV-8), with role, label, serial number, firmware, state and
route; identify a device by its LEDs; connect and disconnect.

- The Devices panel, which the Devices page always holds (`sw_devices_ui`). Every action is a `hub` command
  (`sw_recording/src/hub.rs`). It follows the devices live (DEV-12).
- A button per dedicated view opens it on the first place of the device's API that has the view's trait, also inside a
  place with a view of its own, as `device.dfu` and `plug.pd`. A trait the
  firmware leaves out has its button off, with the reason, once the device is connected. Connect opens a view of the
  whole device alone; a dongle has none, so its views open by their buttons.
- The port over wire_weaver's device list (`sw_devices/src/ww_hub`). No hub is started to list or open a device.
- Devices whose firmware speaks the WireWeaver of 0.20 connect and work. A recorded talk with one is played back in
  `sw_devices/tests/it/older.rs`; projects recorded then open (`sw_commands_tests/tests/it/recorded_before.rs`).
- Roles are named on arrival, `pw0`, `pw1` and on (DEV-10); an open device is mounted under the role it has then
  (`sw_devices/src/roles.rs`).
