---
id: DEV-14
title: Device API view follows its role
status: done
summary: A Device API view opened while its device is away waits for it and opens the device once it connects.
code:
  - crates/domain/sw_recording/src/hub.rs
  - crates/ui/sw_tree_ui/src/panel.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/changes.rs
  - crates/ui/sw_tree_ui/tests/it/tree.rs
  - crates/product/scopewright/tests/it/devices.rs
agents:
  inside: a fault that is fixed
---

Device API view follows its role (bug, fixed): the view opened while its device is away says "No device connected as
ROLE, waiting" and opens the device by itself once it is connected.

- Cause: the hub lists a device as open before `hub.connect` mounts it, so a view that read on that change found
  the role empty and read nothing after. Each mount or unmount is now a change of the devices
  (`sw_recording/src/hub.rs`).
- A device that goes ends its watches; its open places stay for its return, forgotten only for another API
  (`sw_tree_ui/src/panel.rs`).
- The API in a mount slot of the device is followed on its own, without a change to the rest of the view (DEV-40).
- Tests: `sw_commands_tests/tests/it/changes.rs`, `sw_tree_ui/tests/it/tree.rs`, `scopewright/tests/it/devices.rs`.
