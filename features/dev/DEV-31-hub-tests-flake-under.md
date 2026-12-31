---
id: DEV-31
title: Hub tests flake under load
status: done
summary: Hub tests no longer time out on a loaded PC, as a port's maker sets its call deadline.
code:
  - crates/domain/sw_devices/src/ww_hub/mod.rs
agents:
  inside: a fault of tests
---

A first call through the hub opens the device and reads its API. On a loaded PC that takes longer than
wire_weaver_client's default deadline of 1 s of real time.

- `a_device_blinks_open_or_not` failed with `Hub(Unavailable(Timeout))`, `a_device_opens_through_the_hub_and_closes`
  got no firmware, and `a_stamped_item_stands_at_its_devices_time_…` got its items at their arrival.
- A port to a hub of its own takes the deadline from its maker (`HubAt::Socket`, `sw_devices/src/ww_hub/mod.rs`). The
  tests give `ANSWER_MAX` of `sw_hub_testkit`, 25 s, which only finds a hang.
