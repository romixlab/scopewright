---
id: DEV-17
title: Open API connects its device
status: done
summary: Open API on a device not yet connected connects it and shows its API, instead of a Reconnect button.
code:
  - crates/ui/sw_devices_ui/src/model.rs
tests:
  - crates/product/scopewright/tests/it/devices.rs
agents:
  inside: a fault that is fixed
---

Open API connects its device (bug, fixed): Open API on a device not yet connected showed "No device connected" with a
Reconnect button; now it connects the device itself, the step Reconnect took, and shows its API.

- Cause: the command only opened the generic view (`layouts.open_widget`); it never called `hub.connect`.
- `open_api` now calls `hub.connect` before `layouts.open_widget` (`sw_devices_ui/src/model.rs`). Reconnect stays
  for a device that drops after the view opened.
- Test: `scopewright/tests/it/devices.rs`.
