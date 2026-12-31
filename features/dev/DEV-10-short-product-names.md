---
id: DEV-10
title: Short product names
status: done
summary: Roles take the short name a device's API declares, `pw0` and `pw1`; without one the board's number and revision, `b135b` and `b135b_2`.
code:
  - crates/domain/sw_devices/src/ww_hub/list.rs
  - crates/domain/sw_devices/src/roles.rs
  - crates/domain/sw_devices/src/client.rs
  - crates/contracts/sw_api_types/src/ids.rs
tests:
  - crates/domain/sw_devices/tests/it/main.rs
  - crates/ui/sw_devices_ui/tests/it/list.rs
agents:
  inside: how roles get their names on arrival
---

A role once given stays, a person's and one given on arrival.

| What names the device | Its roles |
|---|---|
| the short name of its API | `pw0`, `pw1` |
| its board, from `BoardInfo` | `b135b`, `b135b_2`; `b135` when the board does not tell its revision |
| the number in its API crate's name, until it told its board | `b135`, `b135_2` |
| its product | `thermometer0`, `thermometer1` |

- `arrival_names` in `sw_devices/src/roles.rs` is the one place that names. It takes the board from `Found::board`.
- A browser page opens its device before it names it, so it knows the revision. The desktop's list does not read
  `BoardInfo`, so a board there is named from its API crate.
- Missing: the board in the identity a device shows over USB and the LAN; wire_weaver gets it, and the list then fills
  `Found::board` before a device is opened.
- `_` is valid in a role (`role_is_valid`), so `b135b_2` is a name in a script too.

- `ApiInfo.short_name` from wire_weaver's list (`sw_devices/src/ww_hub/list.rs`); the names in
  `sw_devices/src/roles.rs`. Tests: `sw_devices/tests/it/main.rs`, `sw_devices_ui/tests/it/list.rs`.
