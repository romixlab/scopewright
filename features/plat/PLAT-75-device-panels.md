---
id: PLAT-75
title: Base of the device panels
status: wip
summary: A panel of a device under a role follows typed values, sends requests and shows refusals, in one way for every panel.
code:
  - crates/domain/sw_tree/src/typed.rs
  - crates/domain/sw_tree/src/live.rs
  - crates/domain/sw_tree/src/live/level.rs
  - crates/foundation/sw_describe/src
  - crates/domain/sw_portwright/src/words.rs
  - crates/domain/sw_portwright/src/send.rs
  - crates/ui/sw_device_panels/src/card.rs
  - crates/ui/sw_device_panels/src/device.rs
  - crates/ui/sw_device_panels/src/role.rs
  - crates/ui/sw_device_panels/src/view.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/tree/following.rs
  - crates/tests/sw_panel_testkit/src/bench.rs
related: [PWR-2]
agents:
  inside: what the device panels are built on
---

[docs/wave.md](../../docs/wave.md) says how a panel is built on it, with the Meter panel (PWR-2) as the example.
