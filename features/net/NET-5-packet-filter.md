---
id: NET-5
title: Packet filter
status: wip
summary: A filter such as tcp.port == 443 picks packets, by the field names people know.
code:
  - crates/domain/sw_net/src/filter
  - crates/domain/sw_net/src/reads.rs
  - crates/domain/sw_net/src/streams.rs
  - crates/contracts/sw_net_api
  - fuzz/fuzz_targets/net_filter.rs
tests:
  - crates/domain/sw_net/tests/it
  - crates/tests/sw_commands_tests/tests/it/packets.rs
  - crates/tests/sw_commands_tests/tests/it/capture_texts.rs
related: [NET-1, NET-7, TL-380]
agents:
  area: network
  can: Filter packets by an expression such as tcp.port == 443.
  reach: [net.packets, net.check_filter, net.fields]
  lacks: Patterns with matches are refused.
  words: [display filter, address, port]
---

`net.packets` pages through the packets that pass, `net.check_filter` says what is wrong and where, `net.fields` lists the
names.

- Done: comparisons of numbers, flags, addresses, networks and bytes, sets with ranges, `contains`, `and`, `or`, `not` and
  parentheses.
- A text stands in quotes: `frame.interface_name == "eth0"`, `frame.comment contains "retry"`.
- Done: `tcp.stream` and `udp.stream`, the number of the connection, from the header tracks of the decoder that read the
  capture (`sw_net/src/streams.rs`). Without one the filter is refused with that reason.
- A missing field passes no comparison, not even `!=`.
- Open: `matches`, which answers `NotYet`.
