---
id: NET-5
title: Packet filter
status: wip
summary: A filter such as tcp.port == 443 picks packets, by the field names people know.
code:
  - crates/domain/sw_net/src/filter
  - crates/domain/sw_net/src/reads.rs
  - crates/contracts/sw_net_api
tests:
  - crates/domain/sw_net/tests/it
  - crates/tests/sw_commands_tests/tests/it/packets.rs
related: [NET-1, NET-7]
---

`net.packets` pages through the packets that pass, `net.check_filter` says what is wrong and where, `net.fields` lists the
names.

- Done: one comparison of a number or a flag, and the name of a layer or a field alone.
- Open: `and`, `or`, `not`, parentheses, addresses, networks and bytes. `NotYet` names what is missing.
