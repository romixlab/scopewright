---
id: DEV-10
title: Short product names
status: done
summary: Roles take the short name a device's API declares, `pw0` and `pw1` for Portwrights; a device without one takes its product's name, `portwright0`.
code:
  - crates/domain/sw_devices/src/ww_hub/list.rs
  - crates/domain/sw_devices/src/roles.rs
tests:
  - crates/domain/sw_devices/tests/it/main.rs
  - crates/ui/sw_devices_ui/tests/it/list.rs
---

A role a person gave stays.

- `ApiInfo.short_name` from wire_weaver's list (`sw_devices/src/ww_hub/list.rs`); the names in
  `sw_devices/src/roles.rs`. Tests: `sw_devices/tests/it/main.rs`, `sw_devices_ui/tests/it/list.rs`.
