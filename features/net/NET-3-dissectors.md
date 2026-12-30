---
id: NET-3
title: Dissectors
status: wip
summary: Ethernet, VLAN, ARP, IPv4, IPv6, ICMP, TCP and UDP are read into fields and a track per layer.
code:
  - crates/foundation/sw_dissect/src
  - crates/decoders/sw_decode_net/src
  - crates/domain/sw_net/src/describe
tests:
  - crates/foundation/sw_dissect/tests/it
  - crates/decoders/sw_decode_net/tests/it
related: [NET-1]
---

A dissector is one file of `sw_dissect` and one line in its list. It claims its bytes by the number of the layer before it.

- Done: Ethernet, IPv4 and UDP.
- Open: VLAN, ARP, IPv6, ICMP and TCP. Their dissectors claim nothing yet, so their bytes show as data.
- A cut or damaged frame shows what was read; the `troubles` track says what is wrong and where.
